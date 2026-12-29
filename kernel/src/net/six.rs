//! IPv6: the addresses that the computer makes itself, and what comes with them.
//!
//! What is to be done says [`Slaac`], which hears every frame that the firewall lets in ([`super::port`]). It is done here: its
//! questions go out, and the stack gets the addresses, the router and the name servers. The addresses of four bytes are a
//! matter of [`super::address`], and neither of the two touches those of the other.
//!
//! Where no router offers IPv6 nothing of it is seen: not in the log, and not in `ipconfig`.
//!
//! The addresses are made from a secret, so that they are the same at each start and nobody can tell from them which
//! computer it is in another network. The secret is written to the volume when it has been of use for the first time. Without it
//! the computer has other addresses after the next start, which harms nothing.

use alloc::vec::Vec;
use core::net::Ipv6Addr;

use duffos_abi::{Address6, NetInfo6, net as abi};
use duffos_fs::{FsError, WriteMode};
use duffos_net::ndisc::Frame;
use duffos_net::scope::Subnet;
use duffos_net::slaac::{Act, Event, MOST_ADDRESSES, Own, Slaac, Step};
use duffos_net::{IpAddress, Ipv6};
use duffos_pack::Sha256;
use smoltcp::socket::dns;
use smoltcp::wire::{self, IpCidr};

use super::{Net, millis, with};
use crate::fs;
use crate::klog::{log_info, log_ok, log_warn};
use crate::random;
use crate::room;

/// The secret of this computer. No program is given what is in it.
const SECRET_FILE: &str = "/System/network secret";
/// The folder it is in, which a volume of an early DuffOS does not have.
const SECRET_FOLDER: &str = "/System";
const SECRET_BYTES: usize = 32;

/// So many name servers of each kind are asked for a name. One after the other gets ten seconds, and nobody waits longer.
const MOST_SERVERS_OF_FOUR: usize = 2;
/// The computer is in so many networks at most: the one of its address of four bytes, and one for each of the others.
const MOST_SUBNETS: usize = 1 + MOST_ADDRESSES;

/// The networks that the computer is in.
#[derive(Clone, Copy)]
pub struct Subnets {
    list: [Subnet; MOST_SUBNETS],
    count: usize,
}

impl Subnets {
    pub const NONE: Subnets =
        Subnets { list: [Subnet { address: IpAddress::V4(duffos_net::Ipv4::UNSPECIFIED), prefix: 0 }; MOST_SUBNETS], count: 0 };

    fn push(&mut self, subnet: Subnet) {
        if let Some(place) = self.list.get_mut(self.count) {
            *place = subnet;
            self.count += 1;
        }
    }

    /// Whether there is a way to this address of sixteen bytes: the computer has one of that kind too, and who is asked for is on
    /// its own cable, or a router hands on what is sent there (`is_routed`).
    pub fn lead_to(&self, address: Ipv6, is_routed: bool) -> bool {
        let is_near = || address.is_link_local() || address.is_multicast() || self.iter().any(|own| own.has(address.into()));
        self.iter().any(|own| matches!(own.address, IpAddress::V6(_))) && (is_routed || is_near())
    }
}

impl core::ops::Deref for Subnets {
    type Target = [Subnet];

    fn deref(&self) -> &[Subnet] {
        &self.list[..self.count]
    }
}

impl PartialEq for Subnets {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Default for Subnets {
    fn default() -> Self {
        Self::NONE
    }
}

/// What the addresses are made from.
#[derive(Clone, Copy)]
pub(super) struct Secret {
    bytes: [u8; SECRET_BYTES],
    /// It is on the volume, or it is not to get there.
    is_kept: bool,
}

impl Secret {
    /// Reads it from the volume. If it is not there it is a new one.
    pub fn read() -> Self {
        // One byte more than it has shows a file that is none.
        let mut held = [0; SECRET_BYTES + 1];
        let mut bytes = [0; SECRET_BYTES];
        match fs::read_at(SECRET_FILE, 0, &mut held) {
            Ok(SECRET_BYTES) if held != [0; SECRET_BYTES + 1] => {
                bytes.copy_from_slice(&held[..SECRET_BYTES]);
                Self { bytes, is_kept: true }
            }
            read => {
                // One that could be guessed is good for today. And if the volume cannot be read it may be there.
                let is_good = random::wait_until_ready(0, &|| false);
                random::fill(&mut bytes);
                Self { bytes, is_kept: !is_good || matches!(read, Err(error) if error != FsError::NotFound) }
            }
        }
    }

    /// Writes it to the volume. Not for whoever holds the lock on the network.
    pub fn write(&self) {
        let written = match fs::create_dir(SECRET_FOLDER) {
            Ok(()) | Err(FsError::AlreadyExists) => {
                fs::write(SECRET_FILE, &self.bytes, WriteMode::Replace).and_then(|_| fs::sync(SECRET_FILE))
            }
            Err(error) => Err(error),
        };
        if let Err(error) = written {
            log_warn!("Network secret — {SECRET_FILE} cannot be written ({error}); the IPv6 addresses are others after the next start");
        }
    }
}

/// SHA-256 of the parts, one behind the other.
fn digest(parts: &[&[u8]]) -> [u8; 32] {
    let mut sum = Sha256::new();
    parts.iter().for_each(|part| sum.update(part));
    sum.finish()
}

pub(super) fn to_v6(address: Ipv6) -> Ipv6Addr {
    Ipv6Addr::from(address.0)
}

/// An address as the stack has it.
pub(super) fn to_wire(address: IpAddress) -> wire::IpAddress {
    match address.plain() {
        IpAddress::V4(address) => wire::IpAddress::Ipv4(address.0.into()),
        IpAddress::V6(address) => wire::IpAddress::Ipv6(to_v6(address)),
    }
}

/// Whether an address is one of those in use here for something new that leads to the Internet.
fn is_public(own: &Own) -> bool {
    own.is_used() && own.is_preferred() && own.address.0[0] >> 5 == 0b001
}

impl Net {
    /// Has the computer make itself addresses, or do so no more, as the settings say.
    pub(super) fn set_six(&mut self, on: bool) {
        if on == self.port.six.is_some() {
            return;
        }
        self.port.adapter.hear_groups(on);
        self.port.six = on.then(|| Slaac::new(self.port.adapter.mac(), self.secret.bytes, digest));
        // The cable is said to be in with the next look.
        if !on {
            self.use_six();
        }
    }

    /// Does what is due about these addresses. Returns the secret if it is to be written now, and whether there is more to do at
    /// once: the firewall has to hear of the new addresses.
    pub(super) fn six_turn(&mut self, now_ms: u64) -> (Option<Secret>, bool) {
        let (mut has_changed, mut secret) = (false, None);
        let is_up = self.link.up;
        while let Some(act) = self.port.six.as_mut().and_then(|six| {
            six.link(is_up, now_ms);
            six.next(now_ms)
        }) {
            match act {
                Act::Send(frame) => self.port.send(&frame),
                Act::Changed => {
                    self.use_six();
                    has_changed = true;
                }
                Act::Tell(event) => {
                    self.tell_six(event);
                    if matches!(event, Event::Got { .. }) && !core::mem::replace(&mut self.secret.is_kept, true) {
                        secret = Some(self.secret);
                    }
                }
            }
        }
        (secret, has_changed)
    }

    /// How long nothing is to be done, in milliseconds.
    pub(super) fn six_sleep(&self, now_ms: u64) -> u64 {
        self.port.six.as_ref().map_or(u64::MAX, |six| six.due_ms().saturating_sub(now_ms))
    }

    /// The addresses in use. The one of the cable comes first, for nothing else leads to a neighbour that has only that, and
    /// those that are good for nothing new come last: the stack takes the first one that fits.
    fn six_in_use(&self) -> impl Iterator<Item = &Own> {
        let all = self.port.six.as_ref().map_or(&[][..], Slaac::addresses);
        let of_kind = |is_preferred| all.iter().filter(move |own| own.is_used() && own.is_preferred() == is_preferred);
        of_kind(true).chain(of_kind(false))
    }

    /// Gives the stack the addresses and the router there are now.
    ///
    /// With new addresses it forgets which neighbour has which adapter, and whoever wants an answer at once gets none until it
    /// has asked again. So it is told of nothing that is not new, and of the address of the cable only with one that a
    /// router has given: without a router nobody has a use for it.
    fn use_six(&mut self) {
        let mut list = [None; 1 + MOST_ADDRESSES];
        if self.six_in_use().any(|own| own.router.is_some()) {
            for (place, own) in list.iter_mut().zip(self.six_in_use()) {
                *place = Some(IpCidr::new(to_v6(own.address).into(), own.prefix()));
            }
        }
        let list = list.into_iter().flatten();
        if !list.clone().eq(self.iface.ip_addrs().iter().copied().filter(|own| matches!(own, IpCidr::Ipv6(_)))) {
            self.iface.update_ip_addrs(|addresses| {
                addresses.retain(|own| matches!(own, IpCidr::Ipv4(_)));
                for own in list {
                    // The stack has room for more of them than there ever are.
                    let _ = addresses.push(own);
                }
            });
            // What was begun with an address that is gone gets no answer any more. What was begun with another one goes on.
            let is_own = |address: IpAddress| self.iface.ip_addrs().iter().any(|own| own.address() == to_wire(address));
            self.table.abort_connections(&mut self.sockets, |own| matches!(own, IpAddress::V6(_)) && !is_own(own));
        }
        match self.port.six.as_ref().and_then(Slaac::router) {
            Some((router, _)) => {
                // There is room for one of each kind.
                let _ = self.iface.routes_mut().add_default_ipv6_route(to_v6(router));
            }
            None => {
                self.iface.routes_mut().remove_default_ipv6_route();
            }
        }
        self.use_servers();
    }

    /// Whether the stack has an address of this kind. Without one it would send things as `::1`, which nobody can answer.
    pub(super) fn has_six(&self) -> bool {
        self.iface.ip_addrs().iter().any(|own| matches!(own, IpCidr::Ipv6(_)))
    }

    /// Gives the stack the name servers there are now. Those of four bytes come first: they are there sooner. The others are
    /// asked only with an address of their kind.
    pub(super) fn use_servers(&mut self) {
        let four = self.lease.iter().flat_map(|lease| &lease.dns).take(MOST_SERVERS_OF_FOUR);
        let four = four.map(|server| wire::IpAddress::Ipv4(server.0.into()));
        let has_six = self.has_six();
        let six = self.port.six.iter().filter(|_| has_six).flat_map(Slaac::servers).map(|server| wire::IpAddress::Ipv6(to_v6(server)));
        // Without memory for the list nobody is asked, which says of itself that it fails.
        let servers: Vec<wire::IpAddress> = room::gather(four.chain(six)).unwrap_or_default();
        self.servers = servers.len();
        self.sockets.get_mut::<dns::Socket>(self.dns).update_servers(&servers);
    }

    /// Whether something of a program can go to an address of sixteen bytes, and whether it would get to the Internet with a
    /// public address of its own. With another one it may as well not arrive.
    pub(super) fn six_leads_out(&self) -> (bool, bool) {
        let six = self.port.six.as_ref().filter(|six| self.link.up && six.leads_out());
        (six.is_some(), six.is_some_and(|six| six.addresses().iter().any(is_public)))
    }

    /// The networks the computer is in. That of the cable alone is none: everybody there has such an address, and it says
    /// nothing about where that is.
    pub(super) fn subnets(&self) -> Subnets {
        let mut subnets = Subnets::NONE;
        if let Some(lease) = &self.lease {
            subnets.push(Subnet { address: IpAddress::V4(lease.address), prefix: lease.prefix });
        }
        for own in self.six_in_use().filter(|own| own.router.is_some()) {
            subnets.push(Subnet { address: IpAddress::V6(own.address), prefix: own.prefix() });
        }
        subnets
    }

    fn tell_six(&self, event: Event) {
        match event {
            Event::Got { address, router } => {
                let six = self.port.six.as_ref();
                let prefix = six.and_then(|six| six.addresses().iter().find(|own| own.address == address)).map_or(64, Own::prefix);
                let mut servers = six.into_iter().flat_map(Slaac::servers);
                match (servers.next(), servers.next()) {
                    (None, _) => log_ok!("Got an IPv6 address from the router {router} ({address}/{prefix}; no DNS server)"),
                    (Some(one), None) => log_ok!("Got an IPv6 address from the router {router} ({address}/{prefix}; DNS {one})"),
                    (Some(one), Some(other)) => {
                        log_ok!("Got an IPv6 address from the router {router} ({address}/{prefix}; DNS {one}, {other})");
                    }
                }
            }
            Event::Taken { address, by, is_last } => {
                let then = if is_last { "no other one is tried" } else { "another one is tried" };
                log_warn!("IPv6 — the address {address} is used by another machine ({by}); {then}");
            }
            Event::Alone { router } => log_info!("The router {router} does not offer IPv6 any more; IPv4 is used"),
            Event::WantsDhcp { router } => {
                log_info!("The router {router} wants addresses to be asked for by DHCPv6, which DuffOS does not do; IPv4 is used");
            }
        }
    }
}

impl super::port::Port {
    /// Sends a frame that does not come from the stack.
    fn send(&mut self, frame: &Frame) {
        if self.link_up && self.adapter.can_transmit() && self.adapter.transmit(frame.bytes()) {
            self.sent = true;
        }
    }
}

/// How it stands with these addresses, for a program that asks.
pub fn info() -> NetInfo6 {
    let mut info = NetInfo6::default();
    with(|net| {
        let Some(six) = &net.port.six else {
            return;
        };
        let now_ms = millis();
        info.flags = abi::SIX_ON | if six.wants_dhcp() { abi::SIX_WANTS_DHCP } else { 0 };
        if let Some((router, _)) = six.router() {
            info.flags |= abi::SIX_ROUTER;
            info.router = router.0;
        }
        for (place, server) in info.dns.iter_mut().zip(six.servers()) {
            *place = server.0;
            info.dns_count += 1;
        }
        // Those that are of use first.
        let others = six.addresses().iter().filter(|own| !own.is_used());
        for (place, own) in info.addresses.iter_mut().zip(net.six_in_use().chain(others)) {
            *place = Address6 {
                address: own.address.0,
                valid_left: own.valid_left(now_ms).unwrap_or(u32::MAX),
                prefix: own.prefix(),
                state: match own.step {
                    Step::New | Step::Asked { .. } => abi::SIX_CHECKED,
                    Step::Taken => abi::SIX_TAKEN,
                    Step::Used if own.is_preferred() => abi::SIX_USED,
                    Step::Used => abi::SIX_OLD,
                },
                reserved: [0; 2],
            };
            info.address_count += 1;
        }
    });
    info
}
