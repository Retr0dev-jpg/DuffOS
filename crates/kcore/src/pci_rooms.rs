//! Addresses for devices that have lost theirs.
//!
//! The firmware gives every device an address for each of its blocks of registers, and tells
//! each bridge which addresses it is to let through. If a bridge begins anew it resets what is
//! behind it, and those devices do not know their addresses any more. Nobody else has got them
//! meanwhile, so whoever puts the bridge back to how it was finds them again: they are what the
//! bridge lets through. Which device had which of them does not matter.

use crate::pci::Bar;

/// Addresses from the first to the last, both of them included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub first: u64,
    pub last: u64,
}

impl Span {
    /// What a block of registers takes up. `None` for one without an address, for ports, and for a size
    /// that no block has.
    pub fn of_bar(bar: &Bar) -> Option<Self> {
        match *bar {
            Bar::Memory { address, size, .. } if address != 0 => Self::new(address, size),
            _ => None,
        }
    }

    fn new(first: u64, size: u64) -> Option<Self> {
        Some(Self { first, last: first.checked_add(size.checked_sub(1)?)? })
    }

    fn meets(&self, other: &Self) -> bool {
        self.first <= other.last && other.first <= self.last
    }
}

/// What a bridge lets through to the bus behind it (PCI-to-PCI Bridge Architecture Specification,
/// section 3.2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rooms {
    /// For registers of every kind. It is below 4 GiB.
    registers: Option<Span>,
    /// For memory that may be read ahead of its use.
    memory: Option<Span>,
}

impl Rooms {
    /// By the configuration space of the bridge.
    pub fn of_bridge(read: impl Fn(u8) -> u32) -> Self {
        /// Each half of a register has the upper bits of an address: the first and the last there is.
        const STEP: u64 = 1 << 20;
        /// In the lower bits of the room for memory: the rest of both addresses follows.
        const IS_WIDE: u32 = 1;
        let room = |register: u32, upper: (u32, u32)| {
            let address = |half: u32, upper: u32| u64::from(upper) << 32 | u64::from(half & 0xFFF0) << 16;
            let (first, last) = (address(register, upper.0), address(register >> 16, upper.1) + (STEP - 1));
            // One that nobody has set begins at zero, where the memory of the computer is. One that is
            // closed ends before it begins. And a bridge that is gone answers with nothing but ones.
            (first != 0 && first <= last && register != u32::MAX).then_some(Span { first, last })
        };
        let memory = read(0x24);
        let upper = if memory & 0xF == IS_WIDE { (read(0x28), read(0x2C)) } else { (0, 0) };
        Self { registers: room(read(0x20), (0, 0)), memory: room(memory, upper) }
    }

    /// Where a block of registers like `bar` can go, whatever address stands in that. It goes round what is
    /// `taken`. `None` if there is no room, or if it is one for ports.
    ///
    /// Whoever has several begins with the largest: then none leaves a hole that another could
    /// have filled.
    pub fn place_for(&self, bar: &Bar, taken: &[Span]) -> Option<Span> {
        /// No two blocks share a page, whatever their size: each driver maps its own.
        const PAGE: u64 = 4096;
        let Bar::Memory { size, prefetchable, wide, .. } = *bar else {
            return None;
        };
        if !size.is_power_of_two() {
            return None;
        }
        let step = size.max(PAGE);
        let highest = if wide { u64::MAX } else { u32::MAX.into() };
        // What may be read ahead does well among the registers too, and not the other way round.
        let rooms = [self.memory.filter(|_| prefetchable), self.registers];
        rooms.into_iter().flatten().find_map(|room| {
            let mut first = room.first.checked_next_multiple_of(step)?;
            loop {
                let block = Span::new(first, step)?;
                if block.last > room.last.min(highest) {
                    return None;
                }
                match taken.iter().find(|span| span.meets(&block)) {
                    // It ends behind the beginning of the block, so this goes on.
                    Some(span) => first = span.last.checked_add(1)?.checked_next_multiple_of(step)?,
                    None => return Some(block),
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pci::tests::reader;
    use crate::pci::tests::recorded;

    const MIB: u64 = 1 << 20;

    fn bar(size: u64, prefetchable: bool, wide: bool) -> Bar {
        Bar::Memory { address: 0, size, prefetchable, wide }
    }

    fn address_in(rooms: &Rooms, bar: Bar, taken: &[Span]) -> Option<u64> {
        rooms.place_for(&bar, taken).map(|span| span.first)
    }

    /// The rooms of a bridge with these four registers from 0x20 on.
    fn rooms(registers: [u32; 4]) -> Rooms {
        Rooms::of_bridge(|offset| registers[(offset as usize - 0x20) / 4])
    }

    #[test]
    fn a_bridge_says_what_it_lets_through() {
        let span = |first, last| Some(Span { first, last });
        // One of the emulator, as its firmware has set it up: a room below 4 GiB, and one above.
        let port = Rooms::of_bridge(reader(&recorded::ROOT_PORT));
        assert_eq!(port, Rooms { registers: span(0x8000_0000, 0x801F_FFFF), memory: span(0xC0_0000_0000, 0xC0_1FFF_FFFF) });
        // Closed, as the firmware does it, and one that nobody has set.
        assert_eq!(rooms([0x0000_FFF0, 0x0001_FFF1, u32::MAX, 0]), Rooms { registers: None, memory: None });
        assert_eq!(rooms([0; 4]), Rooms { registers: None, memory: None });
        // Below 4 GiB, where the other two registers mean nothing.
        assert_eq!(rooms([0, 0xE010_E000, 7, 7]).memory, span(0xE000_0000, 0xE01F_FFFF));
        // Up to the last address there is.
        assert_eq!(rooms([0xFFF0_FFF0, 0, 0, 0]).registers, span(0xFFF0_0000, 0xFFFF_FFFF));
        assert_eq!(rooms([0, 0xFFF1_FFF1, u32::MAX, u32::MAX]).memory, span(u64::MAX - MIB + 1, u64::MAX));
        assert_eq!(Rooms::of_bridge(|_| u32::MAX), Rooms { registers: None, memory: None });
    }

    #[test]
    fn every_block_gets_an_address_of_its_own() {
        // Two megabytes for registers.
        let rooms = rooms([0x8010_8000, 0, 0, 0]);
        let mut wanted = [0x4000, 0x100, MIB, 0x1000, 0x2000, 0x1_0000, 0x20];
        wanted.sort_unstable_by_key(|&size| core::cmp::Reverse(size));
        // Somebody has kept his.
        let mut taken = vec![Span { first: 0x8000_4000, last: 0x8000_4FFF }];
        for size in wanted {
            let wide = size == 0x4000;
            let block = rooms.place_for(&bar(size, false, wide), &taken).unwrap();
            assert_eq!(block.last - block.first + 1, size.max(4096));
            assert!(block.first.is_multiple_of(size.max(4096)), "{block:x?} for {size:#x}");
            assert!(0x8000_0000 <= block.first && block.last <= 0x801F_FFFF);
            assert!(taken.iter().all(|other| !other.meets(&block)), "{block:x?} for {size:#x}");
            taken.push(block);
        }
        // The small ones have filled every hole.
        assert_eq!(address_in(&rooms, bar(0x1000, false, false), &taken), Some(0x8000_A000));
    }

    #[test]
    fn a_block_that_has_no_room_gets_no_address() {
        let one = rooms([0x8000_8000, 0, 0, 0]);
        assert_eq!(address_in(&one, bar(MIB, false, false), &[]), Some(0x8000_0000));
        assert_eq!(address_in(&one, bar(2 * MIB, false, false), &[]), None);
        assert_eq!(address_in(&one, bar(MIB, false, false), &[Span { first: 0x800F_FFFF, last: 0x9000_0000 }]), None);
        let all = [Span { first: 0, last: u64::MAX }];
        assert_eq!(address_in(&one, bar(0x1000, false, true), &all), None);
        // At the very end of the addresses.
        let end = rooms([0, 0xFFF1_FFF1, u32::MAX, u32::MAX]);
        assert_eq!(address_in(&end, bar(MIB, true, true), &[]), Some(u64::MAX - MIB + 1));
        assert_eq!(address_in(&end, bar(MIB, true, true), &all), None);
        assert_eq!(address_in(&end, bar(1 << 63, true, true), &[]), None);
        // Ports, and sizes that there are not.
        assert_eq!(address_in(&one, Bar::Io { port: 0, size: 32 }, &[]), None);
        assert_eq!(address_in(&one, bar(0, false, false), &[]), None);
        assert_eq!(address_in(&one, bar(0x3000, false, false), &[]), None);
        assert_eq!(address_in(&rooms([0; 4]), bar(0x1000, true, true), &[]), None);
    }

    #[test]
    fn what_may_be_read_ahead_has_a_room_of_its_own() {
        let both = rooms([0x8000_8000, 0x0001_0001, 0xC0, 0xC0]);
        // Registers are never read ahead, and a register of 32 bits does not reach above 4 GiB.
        assert_eq!(address_in(&both, bar(0x4000, false, true), &[]), Some(0x8000_0000));
        assert_eq!(address_in(&both, bar(0x4000, true, true), &[]), Some(0xC0_0000_0000));
        assert_eq!(address_in(&both, bar(0x4000, true, false), &[]), Some(0x8000_0000));
        // If it is full the other one will do.
        let full = [Span { first: 0xC0_0000_0000, last: 0xC0_000F_FFFF }];
        assert_eq!(address_in(&both, bar(0x4000, true, true), &full), Some(0x8000_0000));
    }

    #[test]
    fn what_a_block_takes_up() {
        let at = |address, size| Bar::Memory { address, size, prefetchable: false, wide: true };
        assert_eq!(Span::of_bar(&at(0x8000_0000, 0x4000)), Some(Span { first: 0x8000_0000, last: 0x8000_3FFF }));
        assert_eq!(Span::of_bar(&at(0, 0x4000)), None);
        assert_eq!(Span::of_bar(&at(u64::MAX - 0xFFF, 0x1000)), Some(Span { first: u64::MAX - 0xFFF, last: u64::MAX }));
        assert_eq!(Span::of_bar(&at(u64::MAX - 0xFFF, 0x2000)), None);
        assert_eq!(Span::of_bar(&Bar::Io { port: 0x60C0, size: 32 }), None);
    }
}
