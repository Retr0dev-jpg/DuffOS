use std::vec::Vec;

use super::*;
use crate::ndisc::tests::{OTHER, OWN, at, message, name_servers, prefix, router};

const HOUR: u32 = 3600;
/// Good for addresses, and all of them are on this cable.
const BOTH: u8 = 0xC0;

/// Mixes the parts, which is enough to tell them apart.
fn digest(parts: &[&[u8]]) -> [u8; 32] {
    let mut state = 0xCBF2_9CE4_8422_2325_u64;
    let mut sum = [0; 32];
    for part in parts {
        for byte in [part.len() as u8].iter().chain(*part) {
            state = (state ^ u64::from(*byte)).wrapping_mul(0x100_0000_01B3);
        }
    }
    for (index, byte) in sum.iter_mut().enumerate() {
        state = (state ^ index as u64).wrapping_mul(0x100_0000_01B3);
        *byte = (state >> 32) as u8;
    }
    sum
}

/// A computer with its cable in, and what it has done so far.
struct Computer {
    slaac: Slaac,
    now_ms: u64,
    sent: Vec<Message<'static>>,
    asked_for_routers: usize,
    told: Vec<Event>,
}

impl Computer {
    fn new(secret: u8) -> Self {
        let mut slaac = Slaac::new(OWN, [secret; 32], digest);
        slaac.link(true, 1000);
        let mut computer = Self { slaac, now_ms: 1000, sent: Vec::new(), asked_for_routers: 0, told: Vec::new() };
        computer.work();
        computer
    }

    /// Does what is to be done now.
    fn work(&mut self) {
        for turn in 0.. {
            assert!(turn < 100, "this has no end");
            match self.slaac.next(self.now_ms) {
                Some(Act::Send(frame)) => match ndisc::read(frame.bytes()).map(|heard| heard.message) {
                    Some(Message::WhoHas { address, wants_it }) => self.sent.push(Message::WhoHas { address, wants_it }),
                    Some(Message::Has { address }) => self.sent.push(Message::Has { address }),
                    _ => self.asked_for_routers += 1,
                },
                Some(Act::Tell(event)) => self.told.push(event),
                Some(Act::Changed) => {}
                None => break,
            }
        }
        assert!(self.slaac.due_ms() > self.now_ms, "it says that there is more to do");
    }

    /// Lets the time go by, and does what is due whenever it is.
    fn wait(&mut self, ms: u64) {
        let end = self.now_ms + ms;
        while self.slaac.due_ms() <= end {
            self.now_ms = self.now_ms.max(self.slaac.due_ms());
            self.work();
        }
        self.now_ms = end;
    }

    fn hears(&mut self, frame: &[u8]) {
        self.slaac.heard(frame, self.now_ms);
        self.work();
    }

    fn hears_router(&mut self, lifetime: u16, options: &[Vec<u8>]) {
        self.hears(&message("fe80::1", "ff02::1", 255, &[router(lifetime, 0), options.concat()].concat()));
    }

    /// Another machine says something about an address: that it has it, or that it is about to take it.
    fn hears_of(&mut self, address: Ipv6, is_there: bool) {
        let kind = if is_there { ndisc::HAS } else { ndisc::ASKS_WHO_HAS };
        let bytes = [&[kind, 0, 0, 0, 0, 0, 0, 0], &address.0[..]].concat();
        let (from, to) = (std::format!("{address}"), std::format!("{}", ndisc::group_of(address)));
        self.hears(&message(if is_there { &from } else { "::" }, if is_there { "ff02::1" } else { &to }, 255, &bytes));
    }

    /// The addresses in use that a router has given the beginning of.
    fn used(&self) -> Vec<Ipv6> {
        self.slaac.addresses().iter().filter(|own| own.is_used() && own.router.is_some()).map(|own| own.address).collect()
    }
}

fn home() -> Vec<u8> {
    prefix("2001:db8:77::", 64, BOTH, 4 * HOUR, 2 * HOUR)
}

#[test]
fn without_a_router_nothing_is_there_but_the_address_of_the_cable() {
    let mut computer = Computer::new(1);
    let own = computer.slaac.addresses()[0];
    assert!(own.address.is_link_local() && !own.is_used());
    assert_eq!(computer.sent, [Message::WhoHas { address: own.address, wants_it: true }]);
    computer.wait(999);
    assert!(!computer.slaac.addresses()[0].is_used(), "there is still time to answer");
    computer.wait(60 * 60 * 1000);
    assert!(computer.slaac.addresses()[0].is_used());
    assert_eq!((computer.asked_for_routers, computer.sent.len(), computer.slaac.leads_out()), (3, 1, false));
    assert_eq!((computer.told.len(), computer.slaac.due_ms()), (0, u64::MAX), "nothing wakes the network for it any more");
}

#[test]
fn a_router_gives_an_address_and_name_servers() {
    let mut computer = Computer::new(1);
    computer.wait(200);
    computer.hears_router(1800, &[home(), name_servers(600, &["2001:db8:77::1", "fe80::1", "2001:db8:77::2"])]);
    assert_eq!(computer.used(), []);
    computer.wait(1000);
    let [address] = computer.used()[..] else { panic!("{:?}", computer.slaac.addresses()) };
    assert_eq!(address.0[..8], at("2001:db8:77::").0[..8]);
    assert_eq!(computer.told, [Event::Got { address, router: at("fe80::1") }]);
    assert!(computer.slaac.leads_out());
    assert_eq!(computer.slaac.router(), Some((at("fe80::1"), OTHER)));
    assert_eq!(computer.slaac.servers().collect::<Vec<_>>(), [at("2001:db8:77::1"), at("fe80::1")], "two and no more");
    assert_eq!((computer.slaac.addresses()[1].prefix(), computer.slaac.addresses()[1].valid_left(computer.now_ms)), (64, Some(4 * HOUR - 1)));
    // It has said what it has: nobody asks again. And it goes on saying so.
    computer.wait(60_000);
    assert_eq!(computer.asked_for_routers, 1);
    computer.hears_router(1800, &[home(), name_servers(600, &["2001:db8:77::1", "fe80::1"])]);
    computer.wait(600_000 - 1);
    assert_eq!((computer.used(), computer.told.len(), computer.slaac.servers().count()), (Vec::from([address]), 1, 2));
    computer.wait(1);
    assert_eq!(computer.slaac.servers().count(), 0, "they were named for so long");
    computer.wait(1_200_000);
    assert_eq!((computer.slaac.leads_out(), computer.used().len()), (false, 1));
    assert_eq!(computer.told[1..], [Event::Alone { router: at("fe80::1") }]);
    // It is back.
    computer.hears_router(1800, &[home()]);
    assert_eq!((computer.slaac.leads_out(), &computer.told[2..]), (true, &[Event::Got { address, router: at("fe80::1") }][..]));
    computer.wait(4 * 60 * 60 * 1000);
    assert_eq!((computer.used().len(), computer.slaac.addresses().len()), (0, 1), "nothing of it is left after its time");
}

/// The same in the same network, and nothing in common with the one in another network or of another computer.
#[test]
fn an_address_says_nothing_about_the_computer() {
    let in_network = |secret, network: &str| {
        let mut computer = Computer::new(secret);
        computer.hears_router(1800, &[prefix(network, 64, BOTH, HOUR, HOUR)]);
        computer.wait(1000);
        computer.used()[0].0[8..].to_vec()
    };
    let first = in_network(1, "2001:db8:77::");
    assert_eq!(in_network(1, "2001:db8:77::"), first);
    for (secret, network) in [(1, "2001:db8:78::"), (2, "2001:db8:77::")] {
        assert_ne!(in_network(secret, network), first);
    }
    assert!(!first.windows(3).any(|part| part == &OWN.0[3..] || part == &OWN.0[..3]), "the adapter can be read in it");
}

#[test]
fn an_address_that_somebody_has_is_not_taken() {
    let mut computer = Computer::new(1);
    computer.hears_router(1800, &[home()]);
    let mut tried = Vec::new();
    for is_there in [true, false, true] {
        let own = *computer.slaac.addresses().last().unwrap();
        assert!(!tried.contains(&own.address) && !own.is_used());
        tried.push(own.address);
        computer.wait(500);
        computer.hears_of(own.address, is_there);
    }
    let taken = |index: usize| Event::Taken { address: tried[index], by: OTHER, is_last: index == 2 };
    assert_eq!(computer.told, [taken(0), taken(1), taken(2)]);
    computer.wait(10_000);
    assert_eq!((computer.used(), computer.slaac.leads_out()), (Vec::new(), false), "three are enough");
    // A router that says the same again does not begin it anew.
    computer.hears_router(1800, &[home()]);
    computer.wait(10_000);
    assert_eq!((computer.used(), computer.told.len()), (Vec::new(), 3));
}

#[test]
fn whoever_wants_an_address_in_use_is_told() {
    let mut computer = Computer::new(1);
    computer.hears_router(1800, &[home()]);
    computer.wait(1000);
    let address = computer.used()[0];
    computer.sent.clear();
    computer.hears_of(address, false);
    assert_eq!(computer.sent, [Message::Has { address }]);
    // That somebody claims to have it changes nothing: anybody could take it away with that.
    computer.hears_of(address, true);
    assert_eq!((computer.used(), computer.sent.len(), computer.told.len()), (Vec::from([address]), 1, 1));
    computer.hears_of(at("2001:db8:77::99"), false);
    assert_eq!(computer.sent.len(), 1, "that is not one of this computer");
}

#[test]
fn what_an_adapter_hears_of_itself_is_nobody_else() {
    let mut computer = Computer::new(1);
    let address = computer.slaac.addresses()[0].address;
    computer.hears(ndisc::ask_before_taking(OWN, address).bytes());
    computer.wait(1000);
    assert_eq!((computer.slaac.addresses()[0].address, computer.slaac.addresses()[0].is_used(), computer.told.len()), (address, true, 0));
}

#[test]
fn the_cable_begins_it_anew() {
    let mut computer = Computer::new(1);
    computer.hears_router(1800, &[home(), name_servers(600, &["2001:db8:77::1"])]);
    computer.wait(1000);
    let address = computer.used()[0];
    computer.slaac.link(false, computer.now_ms);
    assert_eq!(computer.slaac.next(computer.now_ms), Some(Act::Changed));
    assert_eq!((computer.slaac.addresses().len(), computer.slaac.router(), computer.slaac.servers().count()), (0, None, 0));
    computer.hears_router(1800, &[home()]);
    computer.wait(60_000);
    assert!(computer.used().is_empty() && computer.asked_for_routers == 1, "nothing is heard or asked without a cable");
    computer.slaac.link(true, computer.now_ms);
    computer.work();
    assert_eq!(computer.asked_for_routers, 2);
    computer.hears_router(1800, &[home()]);
    computer.wait(1000);
    assert_eq!(computer.used(), [address]);
}

#[test]
fn a_router_that_takes_everything_back_leaves_the_address_for_two_hours() {
    let mut computer = Computer::new(1);
    computer.hears_router(1800, &[home(), name_servers(600, &["2001:db8:77::1"])]);
    computer.wait(1000);
    let nothing = [prefix("2001:db8:77::", 64, BOTH, 0, 0), name_servers(0, &["2001:db8:77::1"])];
    computer.hears_router(0, &nothing);
    assert_eq!((computer.used().len(), computer.slaac.leads_out(), computer.slaac.servers().count()), (1, false, 0));
    assert_eq!(computer.slaac.addresses()[1].valid_left(computer.now_ms), Some(2 * HOUR));
    computer.wait(60 * 60 * 1000);
    // Once more: it is not two hours again.
    computer.hears_router(0, &nothing);
    assert_eq!(computer.slaac.addresses()[1].valid_left(computer.now_ms), Some(HOUR));
    computer.wait(60 * 60 * 1000);
    assert_eq!((computer.used().len(), computer.told.len()), (0, 2));
}

#[test]
fn what_no_address_can_begin_with_is_passed_over() {
    for option in [
        prefix("fe80::", 64, BOTH, HOUR, HOUR),
        prefix("ff02::", 64, BOTH, HOUR, HOUR),
        prefix("::", 64, BOTH, HOUR, HOUR),
        prefix("64:ff9b::", 64, BOTH, HOUR, HOUR),
        prefix("4000::", 64, BOTH, HOUR, HOUR),
        prefix("2001:db8:77::", 48, BOTH, HOUR, HOUR),
        prefix("2001:db8:77::", 65, BOTH, HOUR, HOUR),
        prefix("2001:db8:77::", 0, BOTH, HOUR, HOUR),
        prefix("2001:db8:77::", 255, BOTH, HOUR, HOUR),
        // Not for addresses that machines make themselves; good for less time than for something new; over already.
        prefix("2001:db8:77::", 64, 0x80, HOUR, HOUR),
        prefix("2001:db8:77::", 64, BOTH, HOUR, HOUR + 1),
        prefix("2001:db8:77::", 64, BOTH, 0, 0),
        prefix("2001:db8:77::", 64, BOTH, HOUR, 0),
        name_servers(600, &["ff02::1", "::", "::1", "::ffff:10.0.0.1"]),
    ] {
        let mut computer = Computer::new(1);
        computer.hears_router(1800, core::slice::from_ref(&option));
        computer.wait(5000);
        assert_eq!((computer.used().len(), computer.slaac.servers().count()), (0, 0), "{option:?}");
    }
    // The others of the network may be anywhere.
    let mut computer = Computer::new(1);
    computer.hears_router(1800, &[prefix("fd00:77::", 64, 0x40, FOR_EVER, FOR_EVER)]);
    computer.wait(1000);
    let own = computer.slaac.addresses()[1];
    assert_eq!((own.is_used(), own.prefix(), own.valid_left(computer.now_ms)), (true, 128, None));
}

#[test]
fn a_thousand_networks_and_routers_are_too_many() {
    let mut computer = Computer::new(1);
    for number in 0..1000 {
        let network = std::format!("2001:db8:{number:x}::");
        let options = [prefix(&network, 64, BOTH, HOUR, HOUR), name_servers(600, &[&std::format!("{network}1")])];
        let from = std::format!("fe80::{number:x}:1");
        computer.hears(&message(&from, "ff02::1", 255, &[router(1800, 0), options.concat()].concat()));
        computer.wait(10);
    }
    computer.wait(1000);
    assert_eq!((computer.used().len(), computer.slaac.routers.len(), computer.slaac.servers().count()), (MOST_ADDRESSES, 2, 2));
    assert_eq!(computer.used()[0].0[..8], at("2001:db8::").0[..8], "whoever was there first stays");
    assert_eq!(computer.slaac.servers().last(), Some(at("2001:db8:3e7::1")), "of the servers it is who was named last");
    // A provider with another network each night: what is no longer good for something new makes room.
    let mut computer = Computer::new(1);
    let mut before = None;
    for number in 0..40 {
        let network = std::format!("2001:db8:{number:x}::");
        let over = before.replace(network.clone()).map(|old: std::string::String| prefix(&old, 64, BOTH, 2 * HOUR, 0));
        computer.hears_router(1800, &[over.unwrap_or_default(), prefix(&network, 64, BOTH, 4 * HOUR, 2 * HOUR)]);
        computer.wait(2000);
        let good: Vec<_> = computer.slaac.addresses().iter().filter(|own| own.router.is_some() && own.is_preferred()).collect();
        assert_eq!((good.len(), &good[0].address.0[..8]), (1, &at(&network).0[..8]));
        assert!(computer.slaac.leads_out() && computer.slaac.addresses().len() <= 1 + MOST_ADDRESSES);
    }
    assert_eq!(computer.told.len(), usize::from(MOST_TOLD), "the log gets no line for each of them");
}

#[test]
fn a_router_can_send_for_a_dhcp_server() {
    let mut computer = Computer::new(1);
    for _ in 0..3 {
        computer.hears(&message("fe80::1", "ff02::1", 255, &router(1800, 0x80)));
    }
    assert_eq!((computer.told.as_slice(), computer.slaac.wants_dhcp()), (&[Event::WantsDhcp { router: at("fe80::1") }][..], true));
    // One that has both is content with what the computer makes itself.
    let mut computer = Computer::new(1);
    computer.hears(&message("fe80::1", "ff02::1", 255, &[router(1800, 0x80), home()].concat()));
    computer.wait(1000);
    assert_eq!((computer.used().len(), computer.told.len(), computer.slaac.wants_dhcp()), (1, 1, false));
}

/// Whatever comes, there is an end to it, and every address in use is one that a computer can have.
#[test]
fn rubbish_from_the_cable_does_no_harm() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut computer = Computer::new(1);
    for _ in 0..100_000 {
        let mut bytes = [router(random() as u16 % 3 * 900, random() as u8), home(), name_servers(random() as u32 % 9, &["fe80::1"])].concat();
        if random() % 4 == 0 {
            bytes = [&[ndisc::ASKS_WHO_HAS + random() as u8 % 2, 0, 0, 0, 0, 0, 0, 0], &computer.slaac.addresses()[0].address.0[..]].concat();
        }
        for _ in 0..random() % 6 {
            let index = random() as usize % bytes.len();
            bytes[index] = random() as u8;
        }
        bytes.truncate(8 + random() as usize % bytes.len());
        let from = ["fe80::1", "fe80::2", "::", "2001:db8::1"][random() as usize % 4];
        let mut frame = message(from, "ff02::1", 255 - (random() % 8 / 7) as u8, &bytes);
        if random() % 8 == 0 {
            let index = random() as usize % frame.len();
            frame[index] ^= 1 << (random() % 8);
            frame.truncate(random() as usize % (frame.len() + 1));
        }
        computer.hears(&frame);
        computer.wait(random() % 3000);
        computer.told.clear();
        computer.sent.clear();
        assert!(computer.slaac.addresses().len() <= 1 + MOST_ADDRESSES && computer.slaac.routers.len() <= MOST_ROUTERS);
        assert!(computer.used().iter().all(|address| can_begin(*address)));
        if random() % 1000 == 0 {
            computer.slaac.link(random() % 2 == 0, computer.now_ms);
        }
        if computer.slaac.addresses().is_empty() {
            computer.slaac.link(true, computer.now_ms);
        }
    }
}
