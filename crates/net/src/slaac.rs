//! How the computer gets its addresses of sixteen bytes: it makes them itself (RFC 4862).
//!
//! As soon as the cable is in it takes one that is good on this cable only, and asks for routers. Each router says what the
//! addresses of this network begin with; the rest of an address is worked out here ([`Slaac::made_up`]): the same one each
//! time the computer is in this network, and another one in every other, so that nobody can follow it from one to the next (RFC 7217).
//! Before an address is used, everybody on the cable is asked whether he has it.
//!
//! [`Slaac`] is told when the cable goes in or out ([`Slaac::link`]) and what came in ([`Slaac::heard`]), and says what is to be
//! done ([`Slaac::next`]). It keeps the time by the numbers it is given.
//!
//! What a router says comes from the cable, and anybody can be a router. So everything here has an end: how many addresses,
//! routers and name servers there are, how often an address is tried again, and how much is told.

use alloc::vec::Vec;

use crate::addr::Mac;
use crate::addr6::Ipv6;
use crate::ndisc::{self, Advert, FOR_EVER, Frame, Message, Offer, Prefix};

/// So many addresses there are beside the one of the cable.
pub const MOST_ADDRESSES: usize = 4;
const MOST_ROUTERS: usize = 2;
/// So many name servers are asked that a router has named.
pub const MOST_SERVERS: usize = 2;
/// So often routers are asked for, and so long after the last time.
const MOST_QUESTIONS: u8 = 3;
const ASK_AGAIN_MS: u64 = 4_000;
/// So long somebody who has an address has time to say so.
const CHECK_MS: u64 = 1_000;
/// So many addresses are tried with one beginning, if others have them.
const MOST_TRIES: u8 = 3;
/// A router can shorten the life of an address that is in use to this and no further: anybody could take it away otherwise.
const LEAST_LEFT_S: u32 = 2 * 60 * 60;
/// So much is told as long as the cable stays in.
const MOST_TOLD: u8 = 16;
/// Every such address has as many bits that say which network it is in.
const PREFIX: u8 = 64;

/// What the first addresses of this kind begin with that a cable has.
const LINK_LOCAL: Ipv6 = Ipv6::from_groups([0xfe80, 0, 0, 0, 0, 0, 0, 0]);

/// Makes 32 bytes out of parts, from which nobody can tell what the parts were.
pub type Digest = fn(&[&[u8]]) -> [u8; 32];

/// How far it is with an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nobody was asked yet whether he has it.
    New,
    /// Whoever has it can say so until then.
    Asked { until_ms: u64 },
    Used,
    /// Others have each one that was tried.
    Taken,
}

/// An address of the computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Own {
    pub address: Ipv6,
    pub step: Step,
    /// The router that has said what it begins with. The address of the cable has none.
    pub router: Option<Ipv6>,
    /// Whoever has one that begins like it is on this cable.
    is_on_link: bool,
    /// How many were tried before it.
    tries: u8,
    /// It is good until then, and for something new until then.
    valid_ms: u64,
    preferred_ms: u64,
    /// It is still good for something new.
    is_preferred: bool,
}

impl Own {
    /// How many bits of it are those of the network it is in: all of them if the others of that are not on this cable.
    pub fn prefix(&self) -> u8 {
        if self.is_on_link { PREFIX } else { 128 }
    }

    pub fn is_used(&self) -> bool {
        self.step == Step::Used
    }

    pub fn is_preferred(&self) -> bool {
        self.is_preferred
    }

    /// For how many seconds it is good. `None` if there is no end.
    pub fn valid_left(&self, now_ms: u64) -> Option<u32> {
        seconds_left(self.valid_ms, now_ms)
    }
}

#[derive(Clone, Copy, Debug)]
struct Router {
    address: Ipv6,
    mac: Mac,
    until_ms: u64,
}

#[derive(Clone, Copy, Debug)]
struct Server {
    address: Ipv6,
    until_ms: u64,
    /// When it was named last.
    heard_ms: u64,
}

/// Something for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The computer has this address.
    Got { address: Ipv6, router: Ipv6 },
    /// Somebody else has it, whose adapter this is. Another one is tried if there is one left.
    Taken { address: Ipv6, by: Mac, is_last: bool },
    /// No router hands on any more what goes out of this network.
    Alone { router: Ipv6 },
    /// This router wants addresses to be asked for from a DHCP server.
    WantsDhcp { router: Ipv6 },
}

/// What is to be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Send(Frame),
    /// The addresses, the router or the name servers are others.
    Changed,
    Tell(Event),
}

/// The addresses, routers and name servers of one adapter.
pub struct Slaac {
    mac: Mac,
    secret: [u8; 32],
    digest: Digest,
    is_up: bool,
    /// That of the cable is the first.
    own: Vec<Own>,
    routers: Vec<Router>,
    servers: Vec<Server>,
    /// Routers are asked for so many times more, the next time then.
    questions: u8,
    ask_ms: u64,
    /// Somebody wants to take this address of the computer.
    wanted: Option<Ipv6>,
    has_changed: bool,
    events: Vec<Event>,
    told: u8,
    has_told_of_dhcp: bool,
}

/// When something is over that lasts for so many seconds from now on.
fn end_of(seconds: u32, now_ms: u64) -> u64 {
    if seconds == FOR_EVER { u64::MAX } else { now_ms + u64::from(seconds) * 1000 }
}

fn seconds_left(end_ms: u64, now_ms: u64) -> Option<u32> {
    (end_ms != u64::MAX).then(|| u32::try_from(end_ms.saturating_sub(now_ms).div_ceil(1000)).unwrap_or(FOR_EVER))
}

/// Whether the addresses of a network can begin like this: the public ones, those that somebody gives out in his own network, and
/// those that were there for that before (`fec0::/10`), which QEMU still has.
fn can_begin(network: Ipv6) -> bool {
    network.0[0] >> 5 == 0b001 || network.is_unique_local() || network.0[0] == 0xFE && network.0[1] >> 6 == 0b11
}

fn can_be_a_server(address: Ipv6) -> bool {
    can_begin(address) || address.is_link_local()
}

impl Slaac {
    /// For the adapter with this address. The `secret` is the same at each start, and nobody else knows it.
    pub fn new(mac: Mac, secret: [u8; 32], digest: Digest) -> Self {
        Self {
            mac,
            secret,
            digest,
            is_up: false,
            // All the room there will ever be.
            own: Vec::with_capacity(1 + MOST_ADDRESSES),
            routers: Vec::with_capacity(MOST_ROUTERS),
            servers: Vec::with_capacity(MOST_SERVERS),
            questions: 0,
            ask_ms: 0,
            wanted: None,
            has_changed: false,
            events: Vec::with_capacity(usize::from(MOST_TOLD)),
            told: 0,
            has_told_of_dhcp: false,
        }
    }

    /// The addresses there are, also those that are not used yet.
    pub fn addresses(&self) -> &[Own] {
        &self.own
    }

    /// The router that what goes out of this network is sent to, and its adapter.
    pub fn router(&self) -> Option<(Ipv6, Mac)> {
        self.routers.first().map(|router| (router.address, router.mac))
    }

    /// The name servers that routers have named.
    pub fn servers(&self) -> impl Iterator<Item = Ipv6> {
        self.servers.iter().map(|server| server.address)
    }

    /// Whether something new can go out of this network with one of the addresses.
    pub fn leads_out(&self) -> bool {
        let is_good = |own: &Own| own.router.is_some() && own.is_used() && own.is_preferred;
        !self.routers.is_empty() && self.own.iter().any(is_good)
    }

    /// Whether a router gives out no addresses, but would have them asked for.
    pub fn wants_dhcp(&self) -> bool {
        self.has_told_of_dhcp && self.own.len() <= 1
    }

    /// The cable is in, or it is out. What was known of the network is forgotten with either.
    pub fn link(&mut self, is_up: bool, now_ms: u64) {
        if self.is_up == is_up {
            return;
        }
        self.is_up = is_up;
        self.own.clear();
        self.routers.clear();
        self.servers.clear();
        self.events.clear();
        (self.wanted, self.has_changed, self.told, self.has_told_of_dhcp) = (None, true, 0, false);
        (self.questions, self.ask_ms) = (if is_up { MOST_QUESTIONS } else { 0 }, now_ms);
        if is_up {
            self.begin(LINK_LOCAL, None, true, [u64::MAX; 2]);
        }
    }

    /// The address that begins like this, or the one after so many others have it.
    fn made_up(&self, network: Ipv6, tries: u8) -> Ipv6 {
        let (mut bytes, half) = (network.0, usize::from(PREFIX) / 8);
        let sum = (self.digest)(&[&network.0[..half], &self.mac.0, &self.secret, &[tries]]);
        bytes[half..].copy_from_slice(&sum[..half]);
        Ipv6(bytes)
    }

    /// Takes an address into the list that is good until the two times `ends` say.
    fn begin(&mut self, network: Ipv6, router: Option<Ipv6>, is_on_link: bool, ends: [u64; 2]) {
        let address = self.made_up(network, 0);
        let [valid_ms, preferred_ms] = ends;
        self.own.push(Own { address, step: Step::New, router, is_on_link, tries: 0, valid_ms, preferred_ms, is_preferred: true });
    }

    /// Looks at a frame that came in at this moment.
    pub fn heard(&mut self, frame: &[u8], now_ms: u64) {
        if !self.is_up {
            return;
        }
        // Some adapters hear what they have sent to a group.
        let Some(heard) = ndisc::read(frame).filter(|heard| heard.mac != self.mac) else {
            return;
        };
        match heard.message {
            Message::Router(advert) => self.announced(&advert, heard.mac, now_ms),
            Message::Has { address } => self.is_there(address, heard.mac),
            // Two want the same address at the same moment, or somebody wants one that is taken.
            Message::WhoHas { address, wants_it: true } => {
                self.is_there(address, heard.mac);
                if self.own.iter().any(|own| own.address == address && own.is_used()) {
                    self.wanted = Some(address);
                }
            }
            // That is answered by the stack.
            Message::WhoHas { wants_it: false, .. } => {}
        }
    }

    /// Somebody else has this address. If it is one that the computer is about to take it takes another one.
    fn is_there(&mut self, address: Ipv6, by: Mac) {
        let is_it = |own: &Own| own.address == address && matches!(own.step, Step::New | Step::Asked { .. });
        let Some(index) = self.own.iter().position(is_it) else {
            return;
        };
        let tries = self.own[index].tries + 1;
        let is_last = tries >= MOST_TRIES;
        let next = self.made_up(address, tries);
        let own = &mut self.own[index];
        if is_last {
            own.step = Step::Taken;
        } else {
            (own.address, own.step, own.tries) = (next, Step::New, tries);
        }
        self.tell(Event::Taken { address, by, is_last });
    }

    fn announced(&mut self, advert: &Advert<'_>, mac: Mac, now_ms: u64) {
        let until_ms = end_of(advert.lifetime.into(), now_ms);
        match self.routers.iter().position(|router| router.address == advert.router) {
            // It is gone with the next look.
            Some(index) => {
                self.has_changed |= self.routers[index].mac != mac;
                (self.routers[index].until_ms, self.routers[index].mac) = (until_ms, mac);
            }
            None if advert.lifetime > 0 && self.routers.len() < MOST_ROUTERS => {
                // It is there again, and the address was kept meanwhile.
                let kept = self.own.iter().find(|own| own.router.is_some() && own.is_used()).filter(|_| self.routers.is_empty());
                if let Some(address) = kept.map(|own| own.address) {
                    self.tell(Event::Got { address, router: advert.router });
                }
                self.routers.push(Router { address: advert.router, mac, until_ms });
                self.has_changed = true;
            }
            None => {}
        }
        if advert.lifetime > 0 {
            self.questions = 0;
        }
        let mut has_addresses = false;
        for offer in advert.offers() {
            match offer {
                Offer::Prefix(prefix) => has_addresses |= self.offered(&prefix, advert.router, now_ms),
                Offer::NameServers { servers, seconds } => {
                    servers.iter().take(MOST_SERVERS).for_each(|server| self.named(Ipv6(*server), seconds, now_ms));
                }
            }
        }
        if advert.is_managed && !has_addresses && self.own.len() <= 1 && !self.has_told_of_dhcp {
            self.has_told_of_dhcp = true;
            self.tell(Event::WantsDhcp { router: advert.router });
        }
    }

    /// A router says what addresses begin with here, and for how long. Returns whether that can be the beginning of one.
    fn offered(&mut self, prefix: &Prefix, router: Ipv6, now_ms: u64) -> bool {
        let is_one = prefix.is_for_addresses && prefix.bits == PREFIX && can_begin(prefix.network) && prefix.preferred <= prefix.valid;
        if !is_one {
            return false;
        }
        let half = usize::from(PREFIX) / 8;
        let ends = [end_of(prefix.valid, now_ms), end_of(prefix.preferred, now_ms)];
        if let Some(own) = self.own.iter_mut().find(|own| own.address.0[..half] == prefix.network.0[..half]) {
            self.has_changed |= own.is_on_link != prefix.is_on_link;
            own.is_on_link = prefix.is_on_link;
            // Nobody has proven that he is the router. So an address in use is good for two hours more, whatever he says.
            let least_ms = end_of(LEAST_LEFT_S, now_ms).min(own.valid_ms);
            (own.valid_ms, own.preferred_ms) = (ends[0].max(least_ms), ends[1]);
            return true;
        }
        if prefix.preferred == 0 {
            return true;
        }
        if self.own.len() > MOST_ADDRESSES {
            // An address that is good for nothing new makes room, as when a provider gives another network each night.
            let is_old = |own: &Own| own.router.is_some() && (!own.is_preferred || own.step == Step::Taken);
            let oldest = (0..self.own.len()).filter(|index| is_old(&self.own[*index])).min_by_key(|index| self.own[*index].valid_ms);
            let Some(oldest) = oldest else {
                return true;
            };
            self.own.remove(oldest);
            self.has_changed = true;
        }
        self.begin(prefix.network, Some(router), prefix.is_on_link, ends);
        true
    }

    /// A router names a name server.
    fn named(&mut self, address: Ipv6, seconds: u32, now_ms: u64) {
        let server = Server { address, until_ms: end_of(seconds, now_ms), heard_ms: now_ms };
        if let Some(known) = self.servers.iter_mut().find(|known| known.address == address) {
            *known = server;
            return;
        }
        if seconds == 0 || !can_be_a_server(address) {
            return;
        }
        if self.servers.len() == MOST_SERVERS {
            // Whoever was not named for longer goes. Those that are named together are all as good.
            let oldest = (0..MOST_SERVERS).min_by_key(|index| self.servers[*index].heard_ms);
            let Some(oldest) = oldest.filter(|index| self.servers[*index].heard_ms < now_ms) else {
                return;
            };
            self.servers.remove(oldest);
        }
        self.servers.push(server);
        self.has_changed = true;
    }

    fn tell(&mut self, event: Event) {
        if self.told < MOST_TOLD {
            self.told += 1;
            self.events.push(event);
        }
    }

    /// Lets go of what is over.
    fn look_at_the_time(&mut self, now_ms: u64) {
        let count = (self.own.len(), self.routers.len(), self.servers.len());
        let router = self.router();
        self.own.retain(|own| own.valid_ms > now_ms);
        self.routers.retain(|router| router.until_ms > now_ms);
        self.servers.retain(|server| server.until_ms > now_ms);
        self.has_changed |= (self.own.len(), self.routers.len(), self.servers.len()) != count;
        for own in &mut self.own {
            let is_preferred = own.preferred_ms > now_ms;
            self.has_changed |= own.is_preferred != is_preferred;
            own.is_preferred = is_preferred;
        }
        if let Some((router, _)) = router.filter(|_| self.routers.is_empty()) {
            self.tell(Event::Alone { router });
        }
    }

    /// What is to be done now. To be asked until there is nothing more.
    pub fn next(&mut self, now_ms: u64) -> Option<Act> {
        self.look_at_the_time(now_ms);
        if let Some(address) = self.wanted.take() {
            return Some(Act::Send(ndisc::say_who_has(self.mac, address)));
        }
        if self.questions > 0 && now_ms >= self.ask_ms {
            (self.questions, self.ask_ms) = (self.questions - 1, now_ms + ASK_AGAIN_MS);
            let from = self.own.first().filter(|own| own.is_used()).map(|own| own.address);
            return Some(Act::Send(ndisc::ask_for_routers(self.mac, from)));
        }
        if let Some(own) = self.own.iter_mut().find(|own| own.step == Step::New) {
            own.step = Step::Asked { until_ms: now_ms + CHECK_MS };
            return Some(Act::Send(ndisc::ask_before_taking(self.mac, own.address)));
        }
        while let Some(own) = self.own.iter_mut().find(|own| matches!(own.step, Step::Asked { until_ms } if until_ms <= now_ms)) {
            own.step = Step::Used;
            let (address, router) = (own.address, own.router);
            self.has_changed = true;
            if let Some(router) = router {
                self.tell(Event::Got { address, router });
            }
        }
        // First it is done, then it is told.
        if core::mem::take(&mut self.has_changed) {
            return Some(Act::Changed);
        }
        (!self.events.is_empty()).then(|| Act::Tell(self.events.remove(0)))
    }

    /// When [`Self::next`] has something to do again, if nothing comes in before.
    pub fn due_ms(&self) -> u64 {
        let steps = self.own.iter().map(|own| match own.step {
            Step::New => 0,
            Step::Asked { until_ms } => until_ms,
            Step::Used | Step::Taken => u64::MAX,
        });
        let ends = self.own.iter().map(|own| if own.is_preferred { own.preferred_ms.min(own.valid_ms) } else { own.valid_ms });
        let others = self.routers.iter().map(|router| router.until_ms).chain(self.servers.iter().map(|server| server.until_ms));
        let question = if self.questions > 0 { self.ask_ms } else { u64::MAX };
        let is_waiting = self.wanted.is_some() || self.has_changed || !self.events.is_empty();
        steps.chain(ends).chain(others).chain([question, if is_waiting { 0 } else { u64::MAX }]).min().unwrap_or(u64::MAX)
    }
}

#[cfg(test)]
mod tests;
