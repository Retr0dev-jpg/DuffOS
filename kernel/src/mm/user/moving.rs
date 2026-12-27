//! The way of a page to the disk and back ([`crate::mm::swap`]), as far as the tables of a program are
//! concerned.
//!
//! All of this happens with the lock of the memory of the program held, the requests to the disk too. A
//! thread that touches a page on its way has a page fault, waits for the lock, and looks at the
//! entry once more ([`AddressSpace::bring_back`]).
//!
//! # Out
//!
//! The entries of the pages that go are exchanged first, then all processors forget them. From then on
//! nobody writes to the frames: no thread can, and what the kernel does with the memory of a program it
//! does with the lock held. So what is written to the disk is what the program has left there. When it
//! is on the disk, the frames are free. If it does not get there, the entries come back.
//!
//! # Back
//!
//! The kernel wants a page as well as the program: a system call reads and writes what the program has
//! named. It finds the page by its entry ([`AddressSpace::physical`]) and brings it in on the spot. A
//! page that has come back may go again before the call is over, but not before the lock was let go of,
//! unless the call itself wants memory for the next one. So everything goes piece by piece.

use core::ops::Range;

use duffos_kcore::swap::{self as rules, ACCESSED, Away, LOST, Verdict, decode, encode, goes_along, judge};

use super::super::aside;
use super::super::keeper::{self, Request};
use super::super::memmap::PAGE_SIZE;
use super::super::paging::{ENTRY_ADDRESS, ENTRY_PRESENT, ENTRY_SHARED, clear_in_entry, exchange_entry, read_entry, table_index, write_entry};
use super::super::swap::{self, MOST_AT_ONCE, Waiting, Wish};
use super::super::{phys, tlb};
use super::{AddressSpace, USER_BASE, USER_END, alloc_user_frame, alloc_user_frame_beyond_spare, kept_back};

const _: () = assert!(rules::SHARED == ENTRY_SHARED);

/// The most pages that come back at once: the one that is wanted, and those behind it that went with it.
const BACK_AT_ONCE: usize = 8;
/// Bytes that one table of the lowest level maps.
const TABLE_BYTES: u64 = 512 * PAGE_SIZE;

/// Why a page that is on the disk does not come back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// It cannot be read.
    Unreadable,
    /// There is no memory for it.
    NoRoom,
}

/// What [`AddressSpace::move_out`] has done.
#[derive(Clone, Copy, Debug)]
pub struct Swept {
    /// How many pages went to the disk.
    pub moved: usize,
    /// All pages have been looked at since the last time that was so.
    pub is_round: bool,
}

/// A page that is to go.
#[derive(Clone, Copy)]
struct Going {
    entry: *mut u64,
    /// What the entry was.
    value: u64,
}

impl AddressSpace {
    /// Moves up to [`MOST_AT_ONCE`] pages to the disk that nobody has used for a while, for others who want
    /// the memory. The search goes on where it was the last time, and looks at `looks` pages at the most.
    pub fn move_out(&mut self, looks: usize) -> Swept {
        self.sweep(looks, rules::STAY_FOR_OTHERS, Wish::Room)
    }

    fn sweep(&mut self, looks: usize, stay: usize, wish: Wish) -> Swept {
        let mut pages = [Going { entry: core::ptr::null_mut(), value: 0 }; MOST_AT_ONCE];
        // Whoever exchanges a page makes one place free.
        let most = rules::going_at_once(self.could_go, stay, if wish == Wish::Exchange { 1 } else { MOST_AT_ONCE });
        if most == 0 {
            return Swept { moved: 0, is_round: true };
        }
        let (found, is_round) = self.find_old_pages(looks, &mut pages[..most]);
        if found == 0 {
            return Swept { moved: 0, is_round };
        }
        // If there is not a place for each, the rest stays until the hand comes by the next time.
        let Some((slot, count)) = swap::take_slots(found, wish) else {
            return Swept { moved: 0, is_round };
        };
        let pages = &mut pages[..count];
        for (page, slot) in pages.iter_mut().zip(slot..) {
            // SAFETY: the entries are in tables of this address space, which stay as long as it does. A processor may
            // note this very moment that the page was used, so the two go in one step.
            page.value = unsafe { exchange_entry(page.entry, encode(slot, false, page.value)) };
        }
        // This also makes the processors see that the marks of the pages that were spared are gone.
        tlb::forget_space(self.id, count);
        let mut frames = [0; MOST_AT_ONCE];
        for (frame, page) in frames.iter_mut().zip(pages.iter()) {
            *frame = page.value & ENTRY_ADDRESS;
        }
        let frames = &frames[..count];
        let _leaving = swap::Leaving::new(count);
        // SAFETY: the frames were those of the pages, and are nobody else's. Nobody can write to them any more, as
        // the head of this file says.
        let written = unsafe { swap::write(slot, frames) };
        match written {
            Ok(is_empty) => {
                for (page, slot) in pages.iter().zip(slot..).filter(|_| is_empty) {
                    // SAFETY: as above.
                    unsafe { write_entry(page.entry, encode(slot, true, page.value)) };
                }
                for &frame in frames {
                    phys::free_frames(frame, 1);
                }
                self.away += count;
                self.could_go -= count;
                Swept { moved: count, is_round }
            }
            Err(_) => {
                for (page, slot) in pages.iter().zip(slot..) {
                    // SAFETY: as above; the frame is still the one of the page.
                    unsafe { write_entry(page.entry, page.value) };
                    swap::free_slot(slot);
                }
                Swept { moved: 0, is_round }
            }
        }
    }

    /// Lets the hand go on over `looks` pages at the most, until `pages` is full. Returns how many
    /// pages it has found that go, and whether it has come to the end and begins anew.
    fn find_old_pages(&mut self, mut looks: usize, pages: &mut [Going]) -> (usize, bool) {
        let mut found = 0;
        while let Some((table, start)) = self.next_table(self.hand) {
            for index in table_index(start, 1)..512 {
                if looks == 0 || found == pages.len() {
                    return (found, false);
                }
                looks -= 1;
                let address = (start & !(TABLE_BYTES - 1)) + index as u64 * PAGE_SIZE;
                self.hand = address + PAGE_SIZE;
                if self.held.contains(&address) {
                    continue;
                }
                // SAFETY: a table of this address space, and an index below 512.
                let entry = unsafe { (table as *mut u64).add(index) };
                // SAFETY: as above.
                let value = unsafe { read_entry(entry) };
                match judge(value) {
                    Verdict::Stays => {}
                    // SAFETY: as above.
                    Verdict::Spared => unsafe { clear_in_entry(entry, ACCESSED) },
                    Verdict::Goes => {
                        pages[found] = Going { entry, value };
                        found += 1;
                    }
                }
            }
        }
        self.hand = USER_BASE;
        (found, true)
    }

    /// The table of the lowest level that maps `address`, or the next one that there is, and the first
    /// address from `address` on that it maps.
    fn next_table(&self, mut address: u64) -> Option<(u64, u64)> {
        while address < USER_END {
            let mut table = self.low;
            let mut level = 4;
            while level > 1 {
                // SAFETY: a table of this address space, as in `entry`.
                let entry = unsafe { read_entry((table as *const u64).add(table_index(address, level))) };
                if entry & ENTRY_PRESENT == 0 {
                    break;
                }
                table = entry & ENTRY_ADDRESS;
                level -= 1;
            }
            if level == 1 {
                return Some((table, address));
            }
            // On to what the next entry of that table maps.
            let bytes = PAGE_SIZE << (9 * (u32::from(level) - 1));
            address = (address & !(bytes - 1)) + bytes;
        }
        None
    }

    /// Makes room by moving pages of this address space out, but for `stay` of those that could go. Returns
    /// whether any have gone.
    fn move_own_out(&mut self, stay: usize, wish: Wish) -> bool {
        // As long as there is place enough, many of them go at once.
        let wish = if swap::has_slots(Wish::Room) { Wish::Room } else { wish };
        // In the first round the marks of the pages that were used go away, and in the second the pages.
        // It begins somewhere in the middle, so that makes three times the end.
        let mut rounds = 0;
        while rounds < 3 && swap::has_slots(wish) {
            let swept = self.sweep(usize::MAX, stay, wish);
            if swept.moved != 0 {
                return true;
            }
            rounds += usize::from(swept.is_round);
        }
        false
    }

    /// A frame for a new page or a table of the program. If there is none, some of its own pages go to
    /// the disk for it, or it waits for those of others. That is no reason to use the places that are
    /// kept for pages that come back.
    pub(super) fn new_frame(&mut self) -> Option<u64> {
        self.frame(Wish::Room)
    }

    fn frame(&mut self, wish: Wish) -> Option<u64> {
        let mut waiting = Waiting::new();
        loop {
            if let Some(frame) = alloc_user_frame_beyond_spare() {
                return Some(frame);
            }
            if self.move_own_out(rules::STAY, wish) {
                continue;
            }
            if let Some(frame) = alloc_user_frame() {
                return Some(frame);
            }
            // A page that does not come back now does so later.
            if wish == Wish::Exchange && swap::is_resting() || !waiting.wait_for_room() {
                return None;
            }
        }
    }

    /// A frame for a page that is on the disk. The program was given that page once, so this goes
    /// further than for a new one. If it has given all but what stays with it and there is still none, it
    /// takes one of those that are kept back for the kernel, and does not wait: it has to give that one back
    /// for the next page, so all programs together take no more than one for each. Only close to the mark
    /// at which a program has to go, or if that one was set aside for somebody, it waits for the task. At the
    /// mark it gives one more page of its own for the one that it wants, and in the end it waits until a program
    /// has gone.
    fn frame_for_return(&mut self) -> Option<u64> {
        loop {
            if let Some(frame) = alloc_user_frame_beyond_spare() {
                return Some(frame);
            }
            if !self.move_own_out(rules::STAY, Wish::Exchange) {
                break;
            }
        }
        // As long as `more` frames could be taken before a program has to go.
        let take = |more: usize| if keeper::is_short_after(more) { None } else { phys::alloc_zeroed_frame() };
        let (mut waiting, mut request) = (Waiting::new(), Request::for_a_program());
        loop {
            if let Some(frame) = take(kept_back() / 8 + aside::left_by_programs()) {
                return Some(frame);
            }
            if !swap::is_resting() && waiting.wait_for_room() {
                continue;
            }
            // Somebody may have asked for more than there will ever be. He is refused in the end, and that is no
            // reason to end a program for want of a page that it had already. What was promised to somebody he
            // takes, though, and that does not last.
            if let Some(frame) = take(aside::promised() + 1) {
                return Some(frame);
            }
            // That would be the one for which a program has to go.
            if self.move_own_out(rules::STAY - 1, Wish::Exchange) {
                continue;
            }
            if let Some(frame) = take(aside::promised()) {
                return Some(frame);
            }
            if !request.wait_for_room() {
                return None;
            }
        }
    }

    /// Brings the page at `address` back into `frame`, whose entry is `entry` and says `away`, and
    /// those behind it that went together with it, as far as there is memory for them. Returns the
    /// entry that the page has now.
    fn bring_in(&mut self, address: u64, entry: *mut u64, away: Away, frame: u64) -> Result<u64, Lost> {
        let mut frames = [frame; BACK_AT_ONCE];
        let mut entries = [entry; BACK_AT_ONCE];
        let mut count = 1;
        while count < BACK_AT_ONCE {
            let next = address + count as u64 * PAGE_SIZE;
            let Some(entry) = Self::is_user_page(next).then(|| self.leaf(next, false).ok().flatten()).flatten() else {
                break;
            };
            // SAFETY: an entry of this address space.
            if !goes_along(away, count as u64, unsafe { read_entry(entry) }) {
                break;
            }
            let Some(frame) = alloc_user_frame_beyond_spare() else {
                break;
            };
            (frames[count], entries[count]) = (frame, entry);
            count += 1;
        }
        // The new frames are full of zeros already.
        if !away.is_empty {
            // SAFETY: the frames were just taken and belong to nobody else.
            let mut read = unsafe { swap::read(away.slot, &frames[..count]) };
            if read.is_err() && count > 1 {
                // It may be one of the others that the disk cannot read.
                for frame in &frames[1..count] {
                    phys::free_frames(*frame, 1);
                }
                count = 1;
                // SAFETY: as above.
                read = unsafe { swap::read(away.slot, &frames[..1]) };
            }
            if read.is_err() {
                phys::free_frames(frame, 1);
                // SAFETY: as above.
                unsafe { write_entry(entry, encode(LOST, false, read_entry(entry))) };
                if away.slot != LOST {
                    swap::give_up_slot();
                }
                return Err(Lost::Unreadable);
            }
        }
        for index in 0..count {
            // Only the page that was asked for counts as used.
            let used = if index == 0 { ACCESSED } else { 0 };
            // SAFETY: as above. The page was not there, so no processor remembers anything about it.
            unsafe {
                let rights = decode(read_entry(entries[index])).map_or(away.rights, |away| away.rights);
                write_entry(entries[index], frames[index] | rights | ENTRY_PRESENT | used);
            }
            swap::free_slot(away.slot + index as u64);
        }
        self.away -= count;
        self.could_go += count;
        swap::count_in(count);
        // SAFETY: as above.
        Ok(unsafe { read_entry(entry) })
    }

    /// The entry of a page that is on the disk, for the kernel, which is about to use it: brings it
    /// back. If that cannot be, [`Self::take_lost`] says why.
    pub(super) fn entry_after_return(&mut self, address: u64) -> Option<u64> {
        let page = address & !(PAGE_SIZE - 1);
        let entry = self.leaf(page, false).ok()??;
        // SAFETY: an entry of this address space.
        let value = unsafe { read_entry(entry) };
        let Some(away) = decode(value) else {
            return (value & ENTRY_PRESENT != 0).then_some(value);
        };
        let back = match self.frame_for_return() {
            Some(frame) => self.bring_in(page, entry, away, frame),
            None => Err(Lost::NoRoom),
        };
        back.map_err(|lost| self.lost = Some(lost)).ok()
    }

    /// A thread of the program has found no page at `address`. Returns whether there is one now: it was
    /// on the disk, or another thread was here first.
    pub fn bring_back(&mut self, address: u64) -> bool {
        (USER_BASE..USER_END).contains(&address) && self.entry_after_return(address).is_some()
    }

    /// Why a page of the program did not come back, if one was wanted since the last time this was
    /// asked. The program cannot go on then.
    pub fn take_lost(&mut self) -> Option<Lost> {
        self.lost.take()
    }

    /// Brings all back that is on the disk of `[address, address + length)`, for somebody who is about
    /// to read it with something in his hands that others are waiting for. What does not fit into
    /// memory at once stays where it is, and comes back when it is read.
    pub fn bring_all_back(&mut self, address: u64, length: u64) {
        if self.away == 0 {
            return;
        }
        let end = address.saturating_add(length).min(USER_END);
        let first = (address & !(PAGE_SIZE - 1)).max(USER_BASE);
        // What has come back is not to make room for the rest.
        self.held = Range { start: first, end };
        let mut at = first;
        while let Some((_, page)) = self.next_table(at).filter(|&(_, page)| page < end) {
            at = page + PAGE_SIZE;
            let Some(entry) = Self::is_user_page(page).then(|| self.leaf(page, false).ok().flatten()).flatten() else {
                continue;
            };
            // SAFETY: an entry of this address space.
            let Some(away) = decode(unsafe { read_entry(entry) }) else {
                continue;
            };
            let Some(frame) = self.frame(Wish::Exchange) else {
                break;
            };
            if self.bring_in(page, entry, away, frame).is_err() {
                // Whoever reads it finds out.
                break;
            }
        }
        self.held = 0..0;
    }
}
