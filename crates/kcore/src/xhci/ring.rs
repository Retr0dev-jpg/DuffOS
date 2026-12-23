//! The rings: who writes where next, and who reads.

use super::Trb;

/// The writing side of a command or transfer ring of one segment, whose
/// last TRB is a link back to the first (section 4.9).
///
/// It only keeps count; the memory of the ring belongs to the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Producer {
    /// Number of TRBs in the segment, the link included.
    size: usize,
    /// Index of the next TRB to write.
    enqueue: usize,
    /// The value of the cycle bit that marks a TRB as new.
    cycle: bool,
    /// Whether the TRB written last belongs to the same transfer as the next.
    chained: bool,
}

/// Where the next TRB of a ring goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Index of the TRB in the segment.
    pub index: usize,
    /// The cycle bit to give it.
    pub cycle: bool,
    /// If the ring was wrapped to make room: what the link TRB at the end of the
    /// segment has to be given first, so that the controller follows it.
    pub link: Option<Link>,
}

/// What is said by the link TRB of a ring that goes on at its beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub cycle: bool,
    /// Whether the link is in the middle of a transfer. The controller would
    /// take it for the end of one otherwise.
    pub chained: bool,
}

impl Producer {
    /// A ring of `size` TRBs (at least two), empty, as the controller
    /// expects it when it is told about the ring with a cycle bit of 1.
    pub const fn new(size: usize) -> Self {
        assert!(size >= 2);
        Self {
            size,
            enqueue: 0,
            cycle: true,
            chained: false,
        }
    }

    /// Index of the next TRB that will be written.
    pub fn enqueue_index(&self) -> usize {
        self.enqueue
    }

    /// The cycle bit a new TRB gets at the moment.
    pub fn cycle(&self) -> bool {
        self.cycle
    }

    /// Index of the link TRB.
    pub fn link_index(&self) -> usize {
        self.size - 1
    }

    /// Takes the place of the next TRB. `chained` says that its transfer goes on
    /// in the one after it.
    pub fn place(&mut self, chained: bool) -> Placement {
        let mut link = None;
        if self.enqueue == self.link_index() {
            link = Some(Link {
                cycle: self.cycle,
                chained: self.chained,
            });
            self.cycle = !self.cycle;
            self.enqueue = 0;
        }
        let placement = Placement {
            index: self.enqueue,
            cycle: self.cycle,
            link,
        };
        self.enqueue += 1;
        self.chained = chained;
        placement
    }
}

/// The reading side of the event ring, which has one segment and no link:
/// the controller starts over at its beginning and turns the cycle bit
/// around each time (section 4.9.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consumer {
    size: usize,
    dequeue: usize,
    cycle: bool,
}

impl Consumer {
    /// The reader of an empty event ring of `size` TRBs.
    pub const fn new(size: usize) -> Self {
        assert!(size >= 1);
        Self {
            size,
            dequeue: 0,
            cycle: true,
        }
    }

    /// Index of the next event to look at.
    pub fn index(&self) -> usize {
        self.dequeue
    }

    /// The next event, if the controller has written one, and moves on
    /// behind it. `read` copies the TRB at an index out of the ring.
    ///
    /// The controller writes the cycle bit last, but it may be writing while
    /// the TRB is being copied: the copy then has the new bit, and in front
    /// of it the pointer of an old event. What counts is therefore read once
    /// more, after the bit has said that the event is there. (Without that
    /// the end of a transfer was now and then taken for an old one, and a
    /// USB disk "did not respond".)
    pub fn next_event(&mut self, mut read: impl FnMut(usize) -> Trb) -> Option<Trb> {
        let index = self.dequeue;
        if read(index).cycle() != self.cycle {
            return None;
        }
        self.dequeue += 1;
        if self.dequeue == self.size {
            self.dequeue = 0;
            self.cycle = !self.cycle;
        }
        Some(read(index))
    }
}

#[cfg(test)]
mod tests {
    use super::super::trb::{CYCLE, TYPE_SHIFT};
    use super::super::{completion, trb_type};
    use super::*;

    #[test]
    fn producer_wraps_through_the_link() {
        let mut ring = Producer::new(4);
        assert_eq!(ring.link_index(), 3);
        for index in 0..3 {
            assert_eq!(ring.place(false), Placement { index, cycle: true, link: None });
        }
        // The fourth TRB does not fit: the link is handed over with the old
        // cycle bit, and the ring starts again with the new one.
        assert_eq!(ring.enqueue_index(), 3);
        let link = |cycle, chained| Some(Link { cycle, chained });
        assert_eq!(ring.place(false), Placement { index: 0, cycle: false, link: link(true, false) });
        assert_eq!(ring.place(true), Placement { index: 1, cycle: false, link: None });
        assert_eq!(ring.place(true), Placement { index: 2, cycle: false, link: None });
        // In the middle of a transfer the link says so.
        assert_eq!(ring.place(false), Placement { index: 0, cycle: true, link: link(false, true) });
        assert!(ring.cycle());
        assert_eq!(ring.enqueue_index(), 1);
    }

    #[test]
    fn consumer_follows_the_cycle_bit() {
        // The memory of the ring, and what the controller writes into it.
        let mut memory = [Trb::default(); 3];
        let event = |number: u64, cycle| Trb {
            parameter: number,
            ..Trb::default().with_cycle(cycle)
        };
        let mut ring = Consumer::new(3);
        // Nothing written yet: the memory is zero.
        assert_eq!(ring.next_event(|index| memory[index]), None);
        assert_eq!(ring.index(), 0);
        for index in 0..3 {
            memory[index] = event(index as u64, true);
            assert_eq!(ring.next_event(|index| memory[index]), Some(event(index as u64, true)));
        }
        // Back at the start, where the old events still have the old bit.
        assert_eq!(ring.index(), 0);
        assert_eq!(ring.next_event(|index| memory[index]), None);
        memory[0] = event(3, false);
        assert_eq!(ring.next_event(|index| memory[index]), Some(event(3, false)));
        assert_eq!(ring.index(), 1);
    }

    #[test]
    fn an_event_that_is_written_while_it_is_copied_comes_out_whole() {
        let written = Trb {
            parameter: 0x2000,
            status: (completion::SUCCESS as u32) << 24,
            control: (trb_type::TRANSFER_EVENT as u32) << TYPE_SHIFT | CYCLE,
        };
        // The first copy began before the controller wrote and ended after
        // it: the pointer is still the old one, the cycle bit is new.
        let torn = Trb { parameter: 0x1000, ..written };
        let mut copies = [torn, written].into_iter();
        let event = Consumer::new(1).next_event(|_| copies.next().unwrap());
        assert_eq!(event, Some(written));
    }
}
