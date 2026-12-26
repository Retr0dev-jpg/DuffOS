//! Which interrupt vector belongs to which devices: the books that the kernel's
//! `irq` keeps.
//!
//! Each vector for devices has a slot in a [`Table`]. A device that interrupts
//! by message has one for itself. The devices on one interrupt line share one,
//! and when it arrives each of them is asked whether it was the one.
//!
//! Calling them takes a while, and the table is not locked meanwhile. So an
//! interrupt is booked at its beginning ([`Table::begin`]) and at its end
//! ([`Table::end`]), and a slot is not given to anybody else in between: the
//! answers would be taken for those of the next one.

use crate::acpi::Wiring;

/// How many devices can share a line.
pub const SHARERS: usize = 4;
/// So many interrupts in a row that no device on the line says were its own,
/// and the line has to be masked. Nothing would ever quieten it, and the
/// processor would do nothing else any more.
pub const UNCLAIMED_LIMIT: u32 = 1000;

/// A device in the table: its slot, and its place among those that share it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub slot: usize,
    pub user: usize,
}

/// Why there is no place for a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoPlace {
    /// Every slot is taken.
    NoSlot,
    /// As many as can share the slot do so already.
    TooManySharers,
}

/// A device that has been taken out of the table.
#[derive(Debug, PartialEq, Eq)]
pub struct Removed<U> {
    pub user: U,
    /// How many interrupts were its own.
    pub count: u64,
    /// The line, if it was on one. If it was the last there it has to be masked.
    pub line: Option<Wiring>,
    /// It was the last one in its slot.
    pub last: bool,
}

struct Entry<U> {
    user: U,
    count: u64,
}

struct Slot<U> {
    /// The line it is for; `None` for a message, or if it is free.
    line: Option<Wiring>,
    users: [Option<Entry<U>>; SHARERS],
    /// Interrupts in a row that nobody has claimed.
    unclaimed: u32,
    /// How many processors are between the beginning and the end of one.
    running: u32,
}

impl<U> Slot<U> {
    const FREE: Self = Self {
        line: None,
        users: [const { None }; SHARERS],
        unclaimed: 0,
        running: 0,
    };

    fn is_empty(&self) -> bool {
        self.users.iter().all(Option::is_none)
    }
}

/// The slots of all vectors for devices. `U` is what is known of a device: whom
/// to call, for example.
pub struct Table<U, const SLOTS: usize> {
    slots: [Slot<U>; SLOTS],
}

impl<U, const SLOTS: usize> Default for Table<U, SLOTS> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U, const SLOTS: usize> Table<U, SLOTS> {
    pub const fn new() -> Self {
        Self {
            slots: [const { Slot::FREE }; SLOTS],
        }
    }

    /// Takes the first free slot, as if it had never been used: what arrived
    /// while it was nobody's does not count for the next one.
    fn take_slot(&mut self, line: Option<Wiring>) -> Result<usize, NoPlace> {
        let slot = self.slots.iter().position(|slot| slot.is_empty() && slot.running == 0).ok_or(NoPlace::NoSlot)?;
        self.slots[slot] = Slot { line, ..Slot::FREE };
        Ok(slot)
    }

    /// Gives `user` a slot of its own.
    pub fn add(&mut self, user: U) -> Result<Place, NoPlace> {
        let slot = self.take_slot(None)?;
        self.share(slot, user)
    }

    /// Adds `user` to those that have `slot` already.
    pub fn share(&mut self, slot: usize, user: U) -> Result<Place, NoPlace> {
        let users = &mut self.slots[slot].users;
        let free = users.iter().position(Option::is_none).ok_or(NoPlace::TooManySharers)?;
        users[free] = Some(Entry { user, count: 0 });
        Ok(Place { slot, user: free })
    }

    /// Adds `user` to the slot of its line, which is found by the input where the
    /// line ends. Also returns what is known of the line from those that are on
    /// it already. If that is nothing, `user` is the first, and the line has to be
    /// routed.
    pub fn add_to_line(&mut self, line: Wiring, user: U) -> Result<(Place, Option<Wiring>), NoPlace> {
        let shared = self.slots.iter().position(|slot| slot.line.is_some_and(|known| known.gsi == line.gsi));
        match shared {
            Some(slot) => Ok((self.share(slot, user)?, self.slots[slot].line)),
            None => {
                let slot = self.take_slot(Some(line))?;
                Ok((self.share(slot, user)?, None))
            }
        }
    }

    /// The device at `place`, if it is still there.
    pub fn user_mut(&mut self, place: Place) -> Option<&mut U> {
        Some(&mut self.slots[place.slot].users[place.user].as_mut()?.user)
    }

    /// Takes a device out. It may be about to be called at this moment: see
    /// [`Table::is_running`].
    pub fn remove(&mut self, place: Place) -> Option<Removed<U>> {
        let slot = &mut self.slots[place.slot];
        let Entry { user, count } = slot.users[place.user].take()?;
        let last = slot.is_empty();
        Some(Removed {
            user,
            count,
            line: if last { slot.line.take() } else { slot.line },
            last,
        })
    }

    /// Whether an interrupt of `slot` has begun and not ended: whoever was there
    /// when it began may be called.
    pub fn is_running(&self, slot: usize) -> bool {
        self.slots[slot].running != 0
    }

    /// An interrupt has arrived for `slot`. Returns whom to ask; [`Table::end`]
    /// has to follow.
    pub fn begin(&mut self, slot: usize) -> [Option<&U>; SHARERS] {
        let slot = &mut self.slots[slot];
        slot.running += 1;
        slot.users.each_ref().map(|entry| entry.as_ref().map(|entry| &entry.user))
    }

    /// All have been asked whether the interrupt was theirs. Returns the line if
    /// it has to be given up, which is only said once.
    pub fn end(&mut self, slot: usize, claimed: &[bool; SHARERS]) -> Option<Wiring> {
        let slot = &mut self.slots[slot];
        slot.running -= 1;
        for (entry, &claimed) in slot.users.iter_mut().zip(claimed) {
            if let Some(entry) = entry {
                entry.count += claimed as u64;
            }
        }
        if claimed.contains(&true) {
            slot.unclaimed = 0;
            return None;
        }
        slot.unclaimed = slot.unclaimed.saturating_add(1);
        // A message, or a line that interrupts by changing, comes once and does
        // no harm: the driver has looked at the device before it arrived.
        slot.line.filter(|line| line.level && slot.unclaimed == UNCLAIMED_LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOBODY: [bool; SHARERS] = [false; SHARERS];
    const FIRST: [bool; SHARERS] = [true, false, false, false];
    const SECOND: [bool; SHARERS] = [false, true, false, false];

    fn level(gsi: u32) -> Wiring {
        Wiring { gsi, level: true, active_low: true }
    }

    fn edge(gsi: u32) -> Wiring {
        Wiring { gsi, level: false, active_low: false }
    }

    /// One interrupt from its beginning to its end.
    fn interrupt<const SLOTS: usize>(
        table: &mut Table<char, SLOTS>,
        slot: usize,
        claimed: &[bool; SHARERS],
    ) -> (String, Option<Wiring>) {
        let asked = table.begin(slot).into_iter().flatten().collect();
        (asked, table.end(slot, claimed))
    }

    #[test]
    fn a_message_has_a_slot_of_its_own() {
        let mut table = Table::<char, 3>::new();
        let a = table.add('a').unwrap();
        let b = table.add('b').unwrap();
        assert_eq!((a, b), (Place { slot: 0, user: 0 }, Place { slot: 1, user: 0 }));
        assert_eq!(table.add('c').unwrap().slot, 2);
        assert_eq!(table.add('d'), Err(NoPlace::NoSlot));
        assert_eq!(interrupt(&mut table, b.slot, &FIRST), ("b".into(), None));
        assert_eq!(table.remove(a), Some(Removed { user: 'a', count: 0, line: None, last: true }));
        assert_eq!(table.remove(b), Some(Removed { user: 'b', count: 1, line: None, last: true }));
        // Nobody is there a second time, and the slots are free again.
        assert_eq!(table.remove(b), None);
        assert_eq!(table.user_mut(b), None);
        assert_eq!(table.add('d'), Ok(a));
        assert_eq!(table.user_mut(a), Some(&mut 'd'));
    }

    #[test]
    fn devices_on_a_line_share_a_slot() {
        let mut table = Table::<char, 2>::new();
        let (a, known) = table.add_to_line(level(22), 'a').unwrap();
        assert_eq!(known, None);
        // The second hears what the line is like, also if it says otherwise.
        let (b, known) = table.add_to_line(edge(22), 'b').unwrap();
        assert_eq!((b.slot, known), (a.slot, Some(level(22))));
        let (other, known) = table.add_to_line(edge(9), 'x').unwrap();
        assert!(other.slot != a.slot && known.is_none());
        assert_eq!(table.add_to_line(level(10), 'y'), Err(NoPlace::NoSlot));

        // Both are asked, and each has its own count.
        assert_eq!(interrupt(&mut table, a.slot, &FIRST), ("ab".into(), None));
        assert_eq!(interrupt(&mut table, a.slot, &SECOND), ("ab".into(), None));
        assert_eq!(interrupt(&mut table, a.slot, &[true, true, false, false]), ("ab".into(), None));
        // The line stays until the last one has gone.
        assert_eq!(table.remove(a), Some(Removed { user: 'a', count: 2, line: Some(level(22)), last: false }));
        assert_eq!(interrupt(&mut table, b.slot, &SECOND), ("b".into(), None));
        assert_eq!(table.remove(b), Some(Removed { user: 'b', count: 3, line: Some(level(22)), last: true }));
        // Whoever comes then is the first again and has it routed anew.
        assert_eq!(table.add_to_line(edge(22), 'c').unwrap().1, None);
    }

    #[test]
    fn only_so_many_share_a_line() {
        let mut table = Table::<char, 2>::new();
        let places: Vec<Place> = ('a'..='d').map(|user| table.add_to_line(level(5), user).unwrap().0).collect();
        assert_eq!(table.add_to_line(level(5), 'e'), Err(NoPlace::TooManySharers));
        assert_eq!(interrupt(&mut table, 0, &NOBODY).0, "abcd");
        // The place of one that has gone is given to the next.
        table.remove(places[1]).unwrap();
        assert_eq!(table.add_to_line(level(5), 'f').unwrap().0, places[1]);
    }

    #[test]
    fn a_line_that_nobody_claims_is_given_up_once() {
        let mut table = Table::<char, 1>::new();
        table.add_to_line(level(22), 'a').unwrap();
        for _ in 0..3 {
            // One that is claimed in between, and it begins anew.
            for _ in 1..UNCLAIMED_LIMIT {
                assert_eq!(interrupt(&mut table, 0, &NOBODY).1, None);
            }
            assert_eq!(interrupt(&mut table, 0, &FIRST).1, None);
        }
        for _ in 1..UNCLAIMED_LIMIT {
            assert_eq!(interrupt(&mut table, 0, &NOBODY).1, None);
        }
        assert_eq!(interrupt(&mut table, 0, &NOBODY).1, Some(level(22)));
        // One may have been on its way when it was masked.
        assert_eq!(interrupt(&mut table, 0, &NOBODY).1, None);
    }

    #[test]
    fn what_comes_once_is_never_given_up() {
        let mut table = Table::<char, 2>::new();
        table.add('a').unwrap();
        table.add_to_line(edge(1), 'b').unwrap();
        for _ in 0..3 * UNCLAIMED_LIMIT {
            assert_eq!(interrupt(&mut table, 0, &NOBODY).1, None);
            assert_eq!(interrupt(&mut table, 1, &NOBODY).1, None);
        }
    }

    #[test]
    fn what_came_before_does_not_count_for_the_next_one() {
        // A slot that was nobody's when interrupts arrived, more than it takes to
        // give a line up: that of the next one is given up all the same, and not
        // too early.
        for strays in [1, UNCLAIMED_LIMIT - 1, UNCLAIMED_LIMIT, UNCLAIMED_LIMIT + 1] {
            let mut table = Table::<char, 1>::new();
            for _ in 0..strays {
                assert_eq!(interrupt(&mut table, 0, &NOBODY), (String::new(), None));
            }
            table.add_to_line(level(22), 'a').unwrap();
            for _ in 1..UNCLAIMED_LIMIT {
                assert_eq!(interrupt(&mut table, 0, &NOBODY).1, None);
            }
            assert_eq!(interrupt(&mut table, 0, &NOBODY).1, Some(level(22)));
        }
    }

    #[test]
    fn a_slot_is_not_given_away_while_its_interrupt_runs() {
        let mut table = Table::<char, 2>::new();
        let a = table.add('a').unwrap();
        assert!(!table.is_running(a.slot));
        // Two processors are at it, and another one takes the device out.
        table.begin(a.slot);
        table.begin(a.slot);
        assert_eq!(table.remove(a).unwrap().count, 0);
        assert_eq!(table.add('b').unwrap().slot, 1);
        assert_eq!(table.add('c'), Err(NoPlace::NoSlot));
        assert_eq!(table.end(a.slot, &FIRST), None);
        assert!(table.is_running(a.slot));
        assert_eq!(table.add('c'), Err(NoPlace::NoSlot));
        assert_eq!(table.end(a.slot, &FIRST), None);
        assert!(!table.is_running(a.slot));
        // And the next one does not begin with what the last one has claimed.
        let c = table.add('c').unwrap();
        assert_eq!(c, a);
        assert_eq!(table.remove(c).unwrap().count, 0);
    }
}
