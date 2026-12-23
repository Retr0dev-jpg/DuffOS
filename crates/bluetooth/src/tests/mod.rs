//! The computer's end against an adapter and devices that are played.

mod packets;
mod start;

use crate::played::adapter::{Adapter, Make};
use crate::played::{Device, Said};
use crate::{Host, Neighbour, News, Order, Out};

/// The computer, the adapter, and the time that both have.
struct World {
    host: Host,
    adapter: Adapter,
    now: u64,
    news: Vec<News>,
    /// The adapter hands over what it says in pieces of at most so many bytes.
    piece: usize,
}

const KEYBOARD: u32 = 0x00_2540;
const MOUSE: u32 = 0x00_2580;
const HEADPHONES: u32 = 0x24_0404;

impl World {
    /// An adapter that is off.
    fn new(make: Make, devices: Vec<Device>) -> Self {
        Self {
            host: Host::new("DuffOS"),
            adapter: Adapter::new(make, devices),
            // The computer has been running for a while.
            now: 12_345,
            news: Vec::new(),
            piece: usize::MAX,
        }
    }

    /// An adapter that is on.
    fn on(make: Make, devices: Vec<Device>) -> Self {
        let mut world = Self::new(make, devices);
        world.order(Order::On);
        world.wait_for(1000, |news| matches!(news, News::Ready(_)));
        world.news.clear();
        world
    }

    fn order(&mut self, order: Order) {
        self.host.order(order, self.now);
        self.settle();
    }

    /// Carries everything over that can be said without time passing.
    fn settle(&mut self) {
        self.adapter.set_time(self.now);
        loop {
            while let Some(out) = self.host.next_out() {
                match out {
                    Out::Command(bytes) => self.adapter.command(&bytes),
                }
            }
            self.news.extend(core::iter::from_fn(|| self.host.next_news()));
            let Some(said) = self.adapter.say() else { break };
            match said {
                Said::Event(bytes) => bytes.chunks(self.piece).for_each(|piece| self.host.event(piece, self.now)),
            }
        }
    }

    /// Lets so many milliseconds pass.
    fn run(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.step();
        }
    }

    fn step(&mut self) {
        self.now += 10;
        if self.now % 100 < 10 {
            self.host.tick(self.now);
        }
        self.settle();
    }

    /// Lets time pass until there is this piece of news, but not longer than so
    /// many milliseconds.
    fn wait_for(&mut self, ms: u64, is_it: impl Fn(&News) -> bool) -> News {
        let end = self.now + ms;
        let mut seen = 0;
        loop {
            if let Some(found) = self.news[seen..].iter().find(|&news| is_it(news)) {
                return found.clone();
            }
            seen = self.news.len();
            assert!(self.now < end, "it did not come; there was {:#?}", self.news);
            self.step();
        }
    }

    fn neighbour(&self, name: &str) -> Option<&Neighbour> {
        self.host.neighbours().find(|neighbour| neighbour.name.as_deref() == Some(name))
    }
}
