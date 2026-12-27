//! The packets of a stream: which of them are on their way, and what has become
//! of the others.
//!
//! A stream is an endpoint on which many transfers are under way at a time, so
//! that it never has to wait for the driver: sound and video, whose turn comes
//! every millisecond or more often, and a network adapter, whose frames come
//! when they like. Its packets lie in places of one size, which are used in
//! turn. What a packet is to the controller is one TRB.
//!
//! The controller deals with them in their order, and says of each what has
//! become of it. If it is late, it leaves some out and may say nothing of those:
//! the next one that it does speak of shows which they were. There may be no next
//! one, if it was late for all of them: then it only says that it has nothing left.
//!
//! What a device sends while every place is taken has none, and nothing will ever speak of
//! it. Whoever puts together what comes in has to know where that was, however long it is
//! until he reads that far: so the packet behind such a gap remembers it.
//!
//! This only keeps count. The memory and the ring belong to the driver.

use super::completion;

/// What has become of the packets of a stream since it was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreamCounters {
    /// Packets the device has got or sent.
    pub moved: u64,
    /// Packets the controller was too late for.
    pub missed: u64,
    /// How often it was the turn of the endpoint and there was nothing to send,
    /// or no place for what comes in.
    pub empty: u64,
    /// Packets that did not get through, for another reason.
    pub failed: u64,
}

/// What is known about the packet in a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Packet {
    /// The address of its TRB, while it is on its way.
    trb: u64,
    /// How long it is, or may get.
    length: u32,
    /// The completion code, if it has arrived and is of no use.
    failure: Option<u8>,
    /// Whether there was no place for what the device has sent before it.
    after_gap: bool,
}

/// What an event has changed, see [`Packets::settle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Settled {
    /// How many packets are not on their way any more.
    pub done: u16,
    /// The completion code of the last of them, if it has failed. An endpoint that
    /// is not isochronous stops because of that.
    pub failure: Option<u8>,
}

/// The packets of a stream. `P` has the list of the places, as many as there may
/// be packets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packets<P> {
    /// Whether they come from the device: then they stay in their places until
    /// somebody has read them.
    to_host: bool,
    places: P,
    /// The place of the oldest packet.
    first: usize,
    /// How many have arrived and were not read; they are the oldest.
    arrived: usize,
    /// How many are on their way.
    under_way: usize,
    /// Set when the controller has said that it was late, but not for which packet,
    /// and has spoken of none since.
    late: bool,
    /// Set when there was no place for something that came in, and nothing has arrived since.
    gap: bool,
    counters: StreamCounters,
}

impl<P: AsRef<[Packet]> + AsMut<[Packet]>> Packets<P> {
    /// A stream with all these places free. There are 65535 at the most.
    pub fn new(places: P, to_host: bool) -> Self {
        Self {
            to_host,
            places,
            first: 0,
            arrived: 0,
            under_way: 0,
            late: false,
            gap: false,
            counters: StreamCounters::default(),
        }
    }

    pub fn counters(&self) -> StreamCounters {
        self.counters
    }

    /// The place `distance` packets behind the oldest.
    fn place(&self, distance: usize) -> usize {
        (self.first + distance) % self.places.as_ref().len()
    }

    /// Where the next packet goes, if there is a place left.
    pub fn free_place(&self) -> Option<usize> {
        let taken = self.arrived + self.under_way;
        (taken < self.places.as_ref().len()).then(|| self.place(taken))
    }

    /// The packet at [`Packets::free_place`] is on its way, as the TRB at `trb`.
    /// It has `length` bytes, or takes up to that many.
    pub fn sent(&mut self, trb: u64, length: u32) {
        let Some(place) = self.free_place() else {
            return;
        };
        self.places.as_mut()[place] = Packet {
            trb,
            length,
            failure: None,
            after_gap: false,
        };
        self.under_way += 1;
    }

    /// How many packets wait: to be played by the device, or to be read here.
    pub fn waiting(&self) -> u16 {
        (if self.to_host { self.arrived } else { self.under_way }) as u16
    }

    /// Takes an event of the endpoint: the completion code, what is left of the
    /// TRB, and which TRB it was. One that is about none of the packets under way
    /// changes nothing.
    pub fn settle(&mut self, code: u8, residual: u32, trb: u64) -> Settled {
        let oldest = self.arrived;
        if matches!(code, completion::RING_UNDERRUN | completion::RING_OVERRUN) {
            // It speaks of no packet: the controller has nothing left to do.
            self.counters.empty += 1;
            if !self.late || self.under_way == 0 {
                // Everything that had a place was spoken of before this. What is under way now
                // was put in since.
                self.gap |= self.to_host && code == completion::RING_OVERRUN;
                return Settled::default();
            }
            // It was late for all that it had, and no event will come for those. If
            // every place is taken, nobody can put in another packet that would show
            // it, so the stream would stand still for good. The oldest is one of them
            // for sure. The last may have been put in since, so the others wait for
            // the next event.
            let failure = self.finish(oldest, completion::MISSED_SERVICE, 0);
            return self.settled(1, failure);
        }
        let is_it = |distance: &usize| self.places.as_ref()[self.place(oldest + distance)].trb == trb;
        let Some(skipped) = (0..self.under_way).find(is_it) else {
            self.late |= matches!(code, completion::MISSED_SERVICE | completion::NO_PING_RESPONSE);
            return Settled::default();
        };
        self.late = false;
        for distance in 0..skipped {
            self.finish(oldest + distance, completion::MISSED_SERVICE, 0);
        }
        let failure = self.finish(oldest + skipped, code, residual);
        self.settled(skipped + 1, failure)
    }

    /// The `done` oldest packets that were on their way are so no more.
    fn settled(&mut self, done: usize, failure: Option<u8>) -> Settled {
        self.under_way -= done;
        if self.to_host {
            let place = self.place(self.arrived);
            self.places.as_mut()[place].after_gap = core::mem::take(&mut self.gap);
            self.arrived += done;
        } else {
            self.first = self.place(done);
        }
        Settled {
            done: done as u16,
            failure,
        }
    }

    /// Writes down what has become of a packet. Returns the completion code if it
    /// has failed.
    fn finish(&mut self, distance: usize, code: u8, residual: u32) -> Option<u8> {
        let place = self.place(distance);
        let packet = &mut self.places.as_mut()[place];
        if matches!(code, completion::SUCCESS | completion::SHORT_PACKET) {
            packet.length = packet.length.saturating_sub(residual);
            self.counters.moved += 1;
            return None;
        }
        packet.failure = Some(code);
        if code == completion::MISSED_SERVICE {
            self.counters.missed += 1;
        } else {
            self.counters.failed += 1;
        }
        packet.failure
    }

    /// Whether something is missing in front of the packet that [`Packets::take`] gives next, because
    /// there was no place for it. Says so once.
    pub fn take_gap(&mut self) -> bool {
        let first = self.first;
        self.arrived > 0 && core::mem::take(&mut self.places.as_mut()[first].after_gap)
    }

    /// Takes the oldest packet that has arrived: its place and its length, or the
    /// completion code if it has not come through. The place is free from here on.
    pub fn take(&mut self) -> Option<(usize, Result<usize, u8>)> {
        self.arrived = self.arrived.checked_sub(1)?;
        let place = self.first;
        self.first = self.place(1);
        let packet = self.places.as_ref()[place];
        Some((place, packet.failure.map_or(Ok(packet.length as usize), Err)))
    }

    /// Forgets the packets that are on their way: the controller has stopped and
    /// will do nothing more about them. Those that have arrived can still be read.
    pub fn forget_under_way(&mut self) {
        self.under_way = 0;
        self.late = false;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    const OK: u8 = completion::SUCCESS;
    const SHORT: u8 = completion::SHORT_PACKET;
    const MISSED: u8 = completion::MISSED_SERVICE;
    const BROKEN: u8 = completion::TRANSACTION_ERROR;

    fn done(count: u16) -> Settled {
        Settled { done: count, failure: None }
    }

    #[test]
    fn sound_goes_out_in_its_order() {
        let mut packets = Packets::new([Packet::default(); 3], false);
        for (place, trb) in [(0, 0x100), (1, 0x110), (2, 0x120)] {
            assert_eq!(packets.free_place(), Some(place));
            packets.sent(trb, 192);
        }
        // All places are taken, and one more is not.
        assert_eq!((packets.free_place(), packets.waiting()), (None, 3));
        packets.sent(0x130, 192);
        assert_eq!(packets.waiting(), 3);
        assert_eq!(packets.settle(OK, 0, 0x100), done(1));
        assert_eq!((packets.free_place(), packets.waiting()), (Some(0), 2));
        // It is not told twice, and nobody reads what went out.
        assert_eq!(packets.settle(OK, 0, 0x100), done(0));
        assert_eq!(packets.take(), None);
        packets.sent(0x130, 0);
        assert_eq!(packets.settle(OK, 0, 0x110), done(1));
        assert_eq!(packets.settle(OK, 0, 0x120), done(1));
        assert_eq!(packets.settle(OK, 0, 0x130), done(1));
        assert_eq!(packets.waiting(), 0);
        // Then there was nothing left to play.
        assert_eq!(packets.settle(completion::RING_UNDERRUN, 0, 0x130), done(0));
        assert_eq!(packets.counters(), StreamCounters { moved: 4, missed: 0, empty: 1, failed: 0 });
    }

    #[test]
    fn what_the_controller_was_late_for_is_noticed_later() {
        let mut packets = Packets::new([Packet::default(); 8], false);
        (0..6).for_each(|number| packets.sent(number * 16, 192));
        // It says so itself of the second packet; the first went with it.
        assert_eq!(packets.settle(MISSED, 0, 16), Settled { done: 2, failure: Some(MISSED) });
        // It says so of none in particular: the next event shows which.
        assert_eq!(packets.settle(MISSED, 0, 0x7777), done(0));
        assert_eq!(packets.settle(OK, 0, 64), done(3));
        assert_eq!(packets.waiting(), 1);
        assert_eq!(packets.counters(), StreamCounters { moved: 1, missed: 4, empty: 0, failed: 0 });
        assert_eq!(packets.free_place(), Some(6));
    }

    #[test]
    fn a_stream_goes_on_after_the_controller_was_late_for_all_of_it() {
        for (to_host, nothing_left) in [(false, completion::RING_UNDERRUN), (true, completion::RING_OVERRUN)] {
            let mut packets = Packets::new([Packet::default(); 3], to_host);
            (1..=3).for_each(|number| packets.sent(number * 16, 192));
            // It says that it was late, and not for which. Then it has nothing left
            // to do. No event will come for any of the three, and whoever is to put
            // in the next one waits for a place.
            assert_eq!(packets.settle(MISSED, 0, 0), done(0));
            assert_eq!(packets.settle(nothing_left, 0, 0), Settled { done: 1, failure: Some(MISSED) });
            if to_host {
                assert_eq!(packets.take(), Some((0, Err(MISSED))));
            }
            assert_eq!(packets.free_place(), Some(0));
            assert_eq!(packets.counters(), StreamCounters { moved: 0, missed: 1, empty: 1, failed: 0 });
            // Only one: the last of them may have been put in while the controller
            // was saying so. The next that gets through shows what became of them.
            packets.sent(64, 192);
            assert_eq!(packets.settle(OK, 0, 64), done(3));
            assert_eq!(packets.counters(), StreamCounters { moved: 1, missed: 3, empty: 1, failed: 0 });
            // It is in time again: what is under way when the ring was empty for a
            // moment has been put in since.
            while packets.take().is_some() {}
            packets.sent(80, 192);
            assert_eq!(packets.settle(nothing_left, 0, 0), done(0));
            assert_eq!(packets.settle(OK, 0, 80), done(1));
        }
    }

    #[test]
    fn what_comes_in_waits_until_it_is_read() {
        let mut packets = Packets::new([Packet::default(); 3], true);
        (1..=3).for_each(|number| packets.sent(number * 16, 1000));
        assert_eq!((packets.take(), packets.waiting()), (None, 0));
        assert_eq!(packets.settle(SHORT, 400, 16), done(1));
        // The second is broken, which is known of the third at the same time.
        assert_eq!(packets.settle(BROKEN, 1000, 32), Settled { done: 1, failure: Some(BROKEN) });
        assert_eq!((packets.waiting(), packets.free_place()), (2, None));
        assert_eq!(packets.take(), Some((0, Ok(600))));
        // The place can be used again before the others were read.
        assert_eq!(packets.free_place(), Some(0));
        packets.sent(64, 1000);
        assert_eq!(packets.take(), Some((1, Err(BROKEN))));
        assert_eq!(packets.take(), None);
        // One that has room for nothing, and one that says it has.
        assert_eq!(packets.settle(OK, 0, 64), done(2));
        assert_eq!(packets.take(), Some((2, Err(MISSED))));
        assert_eq!(packets.take(), Some((0, Ok(1000))));
        assert_eq!(packets.counters(), StreamCounters { moved: 2, missed: 1, empty: 0, failed: 1 });
        // More left than there was.
        packets.sent(80, 10);
        assert_eq!(packets.settle(SHORT, 99, 80), done(1));
        assert_eq!(packets.take(), Some((1, Ok(0))));
    }

    #[test]
    fn a_gap_stays_where_it_was() {
        let mut packets = Packets::new([Packet::default(); 3], true);
        let mut trb = 0;
        let mut fill = |packets: &mut Packets<[Packet; 3]>| {
            while packets.free_place().is_some() {
                trb += 16;
                packets.sent(trb, 100);
                assert_eq!(packets.settle(OK, 0, trb), done(1));
            }
        };
        let full = completion::RING_OVERRUN;
        fill(&mut packets);
        assert_eq!(packets.settle(full, 0, 0), done(0));
        // Nothing is missing in front of what was there before.
        assert!(!packets.take_gap());
        assert!(packets.take().is_some());
        // What comes into the place is behind the gap, and in front of the next one, which there is before
        // anybody has read as far as the first.
        fill(&mut packets);
        assert_eq!(packets.settle(full, 0, 0), done(0));
        assert!(!packets.take_gap());
        assert!(packets.take().is_some());
        fill(&mut packets);
        assert_eq!((packets.take_gap(), packets.take().is_some()), (false, true));
        assert_eq!((packets.take_gap(), packets.take().is_some()), (true, true));
        assert_eq!((packets.take_gap(), packets.take_gap()), (true, false));
        assert!(packets.take().is_some());
        // There is nothing behind the last one yet.
        assert_eq!(packets.settle(full, 0, 0), done(0));
        assert_eq!((packets.take_gap(), packets.take()), (false, None));
        fill(&mut packets);
        assert!(packets.take_gap());
        // Whoever sends has nothing that could be lost like that.
        let mut packets = Packets::new([Packet::default(); 3], false);
        assert_eq!(packets.settle(completion::RING_UNDERRUN, 0, 0), done(0));
        packets.sent(16, 100);
        assert_eq!(packets.settle(OK, 0, 16), done(1));
        assert!(!packets.take_gap());
    }

    #[test]
    fn a_stop_leaves_what_has_arrived() {
        let mut packets = Packets::new([Packet::default(); 4], true);
        (1..=4).for_each(|number| packets.sent(number * 16, 100));
        packets.settle(OK, 0, 16);
        packets.forget_under_way();
        assert_eq!((packets.free_place(), packets.waiting()), (Some(1), 1));
        // What is still said about the others is about none of them.
        assert_eq!(packets.settle(OK, 0, 32), done(0));
        assert_eq!(packets.counters().moved, 1);
        // It goes on where it stopped.
        packets.sent(80, 100);
        assert_eq!(packets.settle(OK, 0, 80), done(1));
        assert_eq!(packets.take(), Some((0, Ok(100))));
        assert_eq!(packets.take(), Some((1, Ok(100))));
        assert_eq!(packets.take(), None);
        let mut nowhere = Packets::new([], true);
        assert_eq!((nowhere.free_place(), nowhere.take()), (None, None));
        nowhere.sent(16, 100);
        assert_eq!(nowhere.settle(OK, 0, 16), done(0));
    }

    /// A controller that skips packets, breaks them, and says things twice or that
    /// make no sense, against a simple list of what should be there.
    #[test]
    fn any_order_of_things_keeps_the_packets_in_order() {
        let mut state = 7u32;
        let mut random = |below: u32| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (state >> 16) % below
        };
        for to_host in [false, true] {
            let mut packets = Packets::new([Packet::default(); 5], to_host);
            let mut under_way: VecDeque<u64> = VecDeque::new();
            let mut arrived: VecDeque<(u64, Result<usize, u8>)> = VecDeque::new();
            // Whether there was no place for something, and the first packets behind such gaps.
            let (mut gap, mut behind) = (false, VecDeque::new());
            // Which packet is in which place.
            let mut holds = [0u64; 5];
            let mut next = 16u64;
            let mut late = false;
            for _ in 0..100_000 {
                match random(5) {
                    0 | 1 => {
                        if let Some(place) = packets.free_place() {
                            assert!(under_way.len() + arrived.len() < 5);
                            holds[place] = next;
                            packets.sent(next, 100);
                            under_way.push_back(next);
                            // A ring of 256 TRBs comes back to the same address.
                            next = if next == 255 * 16 { 16 } else { next + 16 };
                        } else {
                            assert_eq!(under_way.len() + arrived.len(), 5);
                        }
                    }
                    2 if !under_way.is_empty() => {
                        let index = random(under_way.len() as u32) as usize;
                        let code = [OK, SHORT, BROKEN, MISSED][random(4) as usize];
                        let settled = packets.settle(code, 30, under_way[index]);
                        assert_eq!(settled.done as usize, index + 1);
                        late = false;
                        if to_host && std::mem::take(&mut gap) {
                            behind.push_back(under_way[0]);
                        }
                        for skipped in under_way.drain(..index) {
                            arrived.push_back((skipped, Err(MISSED)));
                        }
                        let result = if matches!(code, OK | SHORT) { Ok(70) } else { Err(code) };
                        arrived.push_back((under_way.pop_front().unwrap(), result));
                        assert_eq!(settled.failure, result.err());
                    }
                    2 => {
                        assert_eq!(packets.settle(OK, 0, 0xDEAD0), done(0));
                        assert_eq!(packets.settle(completion::RING_UNDERRUN, 0, 0), done(0));
                    }
                    3 => {
                        // It was late, and has nothing left. Without the first, the
                        // second says nothing about what is under way.
                        let says_so = random(2) == 0;
                        if says_so {
                            assert_eq!(packets.settle(MISSED, 0, 0), done(0));
                        }
                        let settled = packets.settle(completion::RING_OVERRUN, 0, 0);
                        late |= says_so;
                        let oldest = if late { under_way.pop_front() } else { None };
                        assert_eq!(settled.done, oldest.is_some() as u16);
                        match oldest {
                            Some(oldest) if to_host && std::mem::take(&mut gap) => behind.push_back(oldest),
                            Some(_) => {}
                            None => gap = true,
                        }
                        arrived.extend(oldest.map(|oldest| (oldest, Err(MISSED))));
                    }
                    _ if to_host => {
                        let is_behind = arrived.front().is_some_and(|(next, _)| behind.front() == Some(next));
                        assert_eq!(packets.take_gap(), is_behind);
                        if is_behind {
                            behind.pop_front();
                        }
                        let expected = arrived.pop_front();
                        let taken = packets.take().map(|(place, result)| (holds[place], result));
                        assert_eq!(taken, expected);
                    }
                    _ => {}
                }
                if !to_host {
                    arrived.clear();
                }
                assert_eq!(packets.waiting() as usize, if to_host { arrived.len() } else { under_way.len() });
            }
            assert!(behind.len() <= 5);
            let counters = packets.counters();
            assert!(counters.moved > 1000 && counters.missed > 1000 && counters.failed > 1000);
        }
    }
}
