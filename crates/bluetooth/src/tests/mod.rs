//! The computer's end against an adapter and devices that are played.

mod channels;
mod documents;
mod kept;
mod links;
mod moments;
mod nonsense;
mod packets;
mod pairing;
mod start;

use duffos_hid::Role;

use crate::address::Address;
use crate::played::adapter::{Adapter, Make};
use crate::played::far::record;
use crate::played::{Device, KEYS, POINTER, Said, Way};
use crate::{Bond, Host, Neighbour, News, Order, Out};

/// The computer, the adapter, and the time that both have.
struct World {
    host: Host,
    adapter: Adapter,
    now: u64,
    news: Vec<News>,
    /// The adapter hands over what it says in pieces of at most so many bytes.
    piece: usize,
}

/// A keyboard on which a number is typed when it is paired, and which comes back
/// by itself.
fn keyboard() -> Device {
    let mut device = Device::new(1, KEYBOARD, "K480");
    device.way = Way::Types;
    device.habits.records = record::of(KEYS, true, true, true);
    device
}

/// A mouse that is taken as it is, and that has to be called.
fn mouse() -> Device {
    let mut device = Device::new(2, MOUSE, "Mouse");
    device.habits.records = record::of(POINTER, true, false, false);
    device
}

/// The address of a device as the computer has it.
fn address_of(device: &Device) -> Address {
    Address::from_bytes(device.address)
}

const KEYBOARD: u32 = 0x00_2540;
const MOUSE: u32 = 0x00_2580;
const HEADPHONES: u32 = 0x24_0404;
/// The random number of every pairing here. The code of it is 420 with three
/// zeros in front.
const CHANCE: u32 = 7_000_420;
/// A report in which the A is down, and one of a mouse that goes to the right.
const AN_A: [u8; 9] = [1, 0, 0, 4, 0, 0, 0, 0, 0];
const A_BIT_RIGHT: [u8; 7] = [2, 0, 5, 0, 0, 0, 0];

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
                    Out::Data(bytes) => self.adapter.data(&bytes),
                }
            }
            self.news.extend(core::iter::from_fn(|| self.host.next_news()));
            let Some(said) = self.adapter.say() else { break };
            match said {
                Said::Event(bytes) => bytes.chunks(self.piece).for_each(|piece| self.host.event(piece, self.now)),
                Said::Data(bytes) => bytes.chunks(self.piece).for_each(|piece| self.host.data(piece, self.now)),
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

    /// Whether there is such a piece of news.
    fn has(&self, is_it: impl Fn(&News) -> bool) -> bool {
        self.news.iter().any(is_it)
    }

    /// Looks for the device and says that it is the one that is wanted.
    fn pair(&mut self, device: &Device) {
        self.order(Order::Scan);
        self.run(400);
        self.order(Order::Stop);
        self.news.clear();
        let address = address_of(device);
        self.order(Order::Pair { address, chance: CHANCE });
    }

    /// Pairs a device, types what is to be typed, and says yes.
    fn pair_well(&mut self, device: &Device) -> Bond {
        self.pair(device);
        let address = address_of(device);
        if matches!(device.way, Way::Types | Way::TypedCode) {
            let News::Type { digits, .. } = self.wait_for(5000, |news| matches!(news, News::Type { .. })) else { unreachable!() };
            self.run(2000);
            self.adapter.type_on(device.address, &digits);
        }
        if device.way == Way::Compares {
            self.wait_for(5000, |news| matches!(news, News::Confirm { .. }));
            self.order(Order::Confirm(address));
        }
        let News::Paired(bond) = self.wait_for(5000, |news| matches!(news, News::Paired(_))) else { unreachable!() };
        self.wait_connected(device);
        bond
    }

    fn wait_connected(&mut self, device: &Device) -> Vec<Role> {
        let wanted = address_of(device);
        let news = self.wait_for(10_000, |news| matches!(news, News::Connected { address, .. } if *address == wanted));
        assert!(self.host.is_connected(wanted));
        match news {
            News::Connected { roles, .. } => roles,
            _ => unreachable!(),
        }
    }

    /// The device sends a report. Says whether the computer has it afterwards.
    fn report(&mut self, device: &Device, report: &[u8]) -> bool {
        self.news.clear();
        if !self.adapter.far(device.address).is_some_and(|far| far.report(report)) {
            return false;
        }
        self.adapter.settle();
        self.run(20);
        let expected = News::Report {
            address: address_of(device),
            bytes: report.to_vec(),
        };
        self.news.contains(&expected)
    }

    fn neighbour(&self, name: &str) -> Option<&Neighbour> {
        self.host.neighbours().find(|neighbour| neighbour.name.as_deref() == Some(name))
    }
}
