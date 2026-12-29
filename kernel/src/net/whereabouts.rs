//! Which network the computer is in, and whether that is one at home: then others may come to the programs that are
//! open to them ([`crate::rights::entrance`]).
//!
//! The router says which one it is, by the address of its adapter ([`Place`]). It is asked for that as soon as the
//! computer has an address, and again now and then: another router is another network. Where it gives out addresses of
//! IPv6 it says who it is with them. Those can be others every day, and it is the same network all the same; it is known by them
//! only where the computer has no other address. An administrator has said in the
//! registry what each network is. One that nobody has said anything about is public, and so is every one until the registry
//! was read, which is not done while the lock on the network is held ([`super::look_again`]).

use duffos_guard::firewall::{ANSWER_PINGS, Network, Place, read_network};
use duffos_guard::reach::{IpAddress, Subnet, scope_of_guest};
use duffos_registry::Value;

use super::six::Subnets;
use super::{Net, firewall, millis, with};
use crate::klog::log_info;
use crate::{registry, room, task};

/// How often the router is asked for its address: while it has not said anything yet, and afterwards.
const ASK_AGAIN_MS: u64 = 1_000;
const LOOK_AGAIN_MS: u64 = 30_000;
/// After so many questions without an answer it is asked as seldom as one that has answered.
const MOST_QUESTIONS: u32 = 10;
/// So often the log says that the network is another one as long as the cable is in. Anybody on it can claim to be the
/// router, and somebody else again.
const MOST_LINES: u32 = 8;

/// Where the computer is.
#[derive(Default)]
pub(super) struct Whereabouts {
    /// Its addresses and their networks.
    pub own: Subnets,
    /// What the network is known by, if its router can be told.
    pub place: Option<Place>,
    pub kind: Network,
    is_said: bool,
    /// When the router was asked last, and how often that was without an answer.
    asked_ms: Option<u64>,
    questions: u32,
    /// The kind that the log has said last, and how often it has.
    told: Network,
    lines: u32,
}

/// The network as whoever asks about it knows it.
#[derive(Clone, Copy)]
pub struct Here {
    /// The first of its addresses of the kind that the network is known by.
    pub own: Subnet,
    pub place: Option<Place>,
    pub kind: Network,
    pub is_said: bool,
}

/// What the registry says about networks.
pub(super) struct Said {
    place: Option<Place>,
    kind: Option<Network>,
    answers_pings: bool,
}

/// What somebody has said about this network.
pub fn said_about(place: Place) -> Option<Network> {
    match registry::read(&place.key()) {
        // Any other word is as good as none.
        Ok(Some(Value::Text(text))) => Some(read_network(Some(&text))),
        _ => None,
    }
}

impl Said {
    /// Reads it. Not for whoever holds the lock on the network.
    pub fn about(place: Option<Place>) -> Self {
        let answers_pings = !matches!(registry::read(ANSWER_PINGS), Ok(Some(Value::YesNo(false))));
        Self { place, kind: place.and_then(said_about), answers_pings }
    }
}

impl Whereabouts {
    /// Whether somebody who is there may come to a port that is open to these.
    pub fn lets_in(&self, open: firewall::Open, from: IpAddress) -> bool {
        self.kind == Network::Home && open.to(scope_of_guest(from, &self.own))
    }

    /// The cable is out: whoever puts it back in may read again where he is.
    pub fn is_cut_off(&mut self) {
        self.lines = 0;
    }
}

impl Net {
    /// Looks whether this is still the same network, and asks the router which one it is. Another one is public until the
    /// registry has said something else. Returns whether that is to be read now.
    pub(super) fn find_out_where(&mut self, now_ms: u64) -> bool {
        let lease = self.lease.as_ref().filter(|_| self.link.up);
        let own = if self.link.up { self.subnets() } else { Subnets::NONE };
        let gateway = lease.and_then(|lease| Some((lease.gateway?, lease.address)));
        self.port.seen.watch(gateway.map(|(gateway, _)| gateway));
        let router = self.port.seen.router();
        let place = match lease.filter(|_| gateway.is_some()) {
            Some(lease) => router.and_then(|router| Place::new(router, lease.address, lease.prefix)),
            None => self.place_of_six().filter(|place| own.iter().any(|own| place.is_known_by(own))),
        };
        let here = &mut self.whereabouts;
        if let Some((gateway, address)) = gateway {
            let is_seldom = router.is_some() || here.questions >= MOST_QUESTIONS;
            let again_ms = if is_seldom { LOOK_AGAIN_MS } else { ASK_AGAIN_MS };
            if here.asked_ms.is_none_or(|asked| now_ms.saturating_sub(asked) >= again_ms) {
                here.asked_ms = Some(now_ms);
                here.questions = if router.is_some() { 0 } else { here.questions + 1 };
                self.port.ask_who_has(gateway, address);
            }
        }
        if (here.own, here.place) == (own, place) {
            return false;
        }
        // An address of IPv6 that comes or goes is no reason to ask the router anew.
        if here.own.first() != own.first() {
            (here.asked_ms, here.questions) = (None, 0);
        }
        if own.is_empty() {
            // The next one is a public one at first, as after the start, until its router has said who it is. The log says
            // so of none: with the cable back in at home it would not be true.
            here.told = Network::Public;
        }
        let is_the_same = place.is_some() && here.place == place;
        here.own = own;
        if is_the_same {
            // Only what is in the own network is another question now, and it is judged again.
            self.is_in(self.whereabouts.kind);
        } else {
            (here.place, here.is_said) = (place, false);
            self.is_in(Network::Public);
        }
        firewall::is_in_another_network();
        true
    }

    /// What the network is known by if the computer has no address of four bytes there with a router. While a DHCP server may
    /// still give it one it is not known: the network would be one thing now and another in a second.
    fn place_of_six(&self) -> Option<Place> {
        let may_come = self.dhcp.is_some() && self.lease.is_none() && !self.told_no_answer;
        let (_, router) = self.port.six.as_ref()?.router().filter(|_| !may_come)?;
        Place::of_router(router)
    }

    /// The network is of this kind.
    fn is_in(&mut self, kind: Network) {
        self.whereabouts.kind = kind;
        // Without memory for the list what comes from the own network is taken for something of the Internet, which is no
        // more than that may do.
        let own = room::gather(self.whereabouts.own.iter().copied()).unwrap_or_default();
        self.port.firewall.set_network(kind, own);
    }

    /// Goes by what the registry says, if the computer is still where it was when that was read.
    pub(super) fn has_read(&mut self, said: &Said) {
        self.port.firewall.set_answers_pings(said.answers_pings);
        if said.place != self.whereabouts.place {
            return;
        }
        self.whereabouts.is_said = said.kind.is_some();
        let kind = said.kind.unwrap_or_default();
        if kind != self.whereabouts.kind {
            self.is_in(kind);
        }
        let here = &mut self.whereabouts;
        // Without a network there is nothing to say.
        if !here.own.is_empty() && here.told != kind {
            here.told = kind;
            here.lines += 1;
            match kind {
                _ if here.lines > MOST_LINES => {}
                Network::Home => log_info!("Network is one at home (other devices can reach the programs that are open to them)"),
                Network::Public => log_info!("Network is a public one (nobody can connect to this computer)"),
            }
        }
    }
}

/// The network the computer is in, if it is in one.
pub fn here() -> Option<Here> {
    with(|net| {
        let Whereabouts { own, place, kind, is_said, .. } = net.whereabouts;
        // An address set by hand can be the first one and have no router, where IPv6 has one.
        let own = own.iter().find(|own| place.is_none_or(|place| place.is_known_by(own)))?;
        Some(Here { own: *own, place, kind, is_said })
    })
    .flatten()
}

/// Waits a moment for the router to say who it is: right after the computer has got its address nobody knows that yet.
pub fn wait_for_the_router(stop: &dyn Fn() -> bool) {
    let end = millis() + ASK_AGAIN_MS;
    while here().is_some_and(|here| here.place.is_none()) && millis() < end && !stop() {
        task::wait_timeout(20);
    }
}
