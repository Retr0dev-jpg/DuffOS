//! How much room is set aside for memory that is moved to the disk.
//!
//! What the partition looks like, and why it is one, is in [`duffos_fs::swap`].

use crate::device::MIB;

/// The smallest and the largest such partition, in sectors.
const LEAST: u64 = 512 * MIB;
const MOST: u64 = 8 * 1024 * MIB;
/// It takes one part in this many of the room there is, and no more.
const PART: u64 = 10;

/// How many sectors are set aside on a computer with `memory` bytes, out of
/// `room` sectors: as many as it has memory, within bounds. Zero if that would
/// be too little to be of use.
pub fn sectors_for(memory: u64, room: u64) -> u64 {
    let wanted = (memory / 512).clamp(LEAST, MOST).min(room / PART) / MIB * MIB;
    if wanted < LEAST { 0 } else { wanted }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * MIB;

    #[test]
    fn it_is_as_large_as_the_memory_within_bounds() {
        let gib = |memory: u64, room: u64| sectors_for(memory * 1024 * 1024 * 1024, room * GIB);
        assert_eq!(gib(4, 500), 4 * GIB);
        assert_eq!(gib(64, 500), 8 * GIB);
        assert_eq!(sectors_for(96 * 1024 * 1024, 500 * GIB), 512 * MIB);
        // Not more than a tenth of the room, and then not less than what is of
        // use.
        assert_eq!(gib(16, 64), 64 * GIB / 10 / MIB * MIB);
        assert_eq!(sectors_for(u64::MAX, 5120 * MIB), 512 * MIB);
        assert_eq!(sectors_for(u64::MAX, 5119 * MIB), 0);
        assert_eq!(gib(16, 0), 0);
    }
}
