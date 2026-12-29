//! The lab as a router for IPv6: what it announces, and what else goes over a cable that such a router is on.
//!
//! * `lab router6 on [<network>]` has it announce a network (`2001:db8:77::` by itself), itself as the router (`fe80::1`) and as the
//!   name server (`2001:db8:77::1`). It does so at once, and whenever somebody asks for routers. If there was another
//!   network before, that one is good for nothing new any more, as when a provider gives a home another one.
//! * `lab router6 off` takes all of it back, and says nothing more.
//! * `lab router6 dhcp` announces a router that gives out no addresses, but would have them asked for.
//! * `lab router6 taken <count>`: so many times more somebody has the address that the guest is about to take.
//! * `lab router6 many`: another router announces as many networks as fit into a frame, over and over.
//! * `lab router6 rubbish`: advertisements in which something is wrong, each with a network that nobody is to have, and
//!   bytes that are nothing.
//!
//! With it the lab has more addresses: `fe80::1`, the first one of the network, and `2001:db8:99::7` on its Internet. It runs
//! the same there as at the others, but the way to the last one goes through a tunnel, as with many a provider: a packet that is
//! longer than what every cable has to take is lost there, and nobody but the log of the lab says so ([`lost_in_the_tunnel`]). The frames are made here, for the stack of the lab knows nothing of name servers in
//! them, and makes none that are wrong.

use std::net::Ipv6Addr;

use smoltcp::wire::{
    EthernetAddress, EthernetFrame, EthernetProtocol, EthernetRepr, Icmpv6Message, Icmpv6Packet, IpProtocol, Ipv6Packet, Ipv6Repr,
};

use crate::Result;

/// The router.
pub const ROUTER: Ipv6Addr = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
/// The server on the Internet of the lab, from the addresses that are kept free for examples.
pub const ELSEWHERE: Ipv6Addr = Ipv6Addr::new(0x2001, 0xdb8, 0x99, 0, 0, 0, 0, 7);
/// The network it announces if a scenario names none.
const NETWORK: Ipv6Addr = Ipv6Addr::new(0x2001, 0xdb8, 0x77, 0, 0, 0, 0, 0);
/// The longest packet that gets there: what RFC 8200 has every cable take.
const TUNNEL: usize = 1280;
/// What nobody is to have an address of.
const WRONG: Ipv6Addr = Ipv6Addr::new(0x2001, 0xdb8, 0xbad, 0, 0, 0, 0, 0);
const EVERYBODY: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);
/// Whoever has the address already that the guest wants.
const SOMEBODY: EthernetAddress = EthernetAddress([0x02, 0x4C, 0x41, 0x42, 0x00, 0x09]);
/// How long the router, the network and the name server are good, in seconds.
const ROUTER_SECONDS: u16 = 1800;
const VALID_SECONDS: u32 = 7200;
const PREFERRED_SECONDS: u32 = 3600;
const SERVER_SECONDS: u32 = 1800;
/// So many addresses of the guest are remembered.
const MOST_GUESTS: usize = 16;
/// How many frames of `many` and of bytes that are nothing there are.
const MANY: u16 = 20;
const NOTHING: usize = 300;

/// How many bytes a packet has that does not get through the tunnel, on its way to the server on the Internet or back.
pub fn lost_in_the_tunnel(frame: &[u8]) -> Option<usize> {
    let frame = EthernetFrame::new_checked(frame).ok().filter(|frame| frame.ethertype() == EthernetProtocol::Ipv6)?;
    let packet = Ipv6Packet::new_checked(frame.payload()).ok()?;
    let goes_there = [packet.src_addr(), packet.dst_addr()].contains(&ELSEWHERE);
    Some(packet.total_len()).filter(|bytes| goes_there && *bytes > TUNNEL)
}

/// What a scenario wants of the router.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    On(Ipv6Addr),
    Off,
    Dhcp,
    Taken(u32),
    Many,
    Rubbish,
}

impl Wish {
    /// Reads the words behind `lab router6`.
    pub fn parse(words: &[String]) -> Result<Wish> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        Ok(match words[..] {
            ["on"] => Wish::On(NETWORK),
            ["on", network] => {
                let network: Ipv6Addr = network.parse().map_err(|_| format!("lab: {network:?} is not a network"))?;
                if network.segments()[4..] != [0; 4] {
                    return Err(format!("lab: the last half of a network is zero, not {network}").into());
                }
                Wish::On(network)
            }
            ["off"] => Wish::Off,
            ["dhcp"] => Wish::Dhcp,
            ["taken", count] => Wish::Taken(count.parse()?),
            ["many"] => Wish::Many,
            ["rubbish"] => Wish::Rubbish,
            _ => return Err(format!("lab: router6 can be on, off, dhcp, taken, many or rubbish, not {words:?}").into()),
        })
    }
}

/// What the router says when somebody asks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Says {
    Nothing,
    Network(Ipv6Addr),
    AskADhcpServer,
}

/// The router.
pub struct Six {
    says: Says,
    taken: u32,
    /// The addresses that the guest has or wants, the last one behind, and its adapter.
    guests: Vec<Ipv6Addr>,
    guest: Option<EthernetAddress>,
    seed: u64,
}

/// What comes of something: lines for the scenario, and frames for the guest.
#[derive(Default)]
pub struct Done {
    pub said: Vec<String>,
    pub frames: Vec<Vec<u8>>,
}

impl Six {
    pub fn new() -> Self {
        Self { says: Says::Nothing, taken: 0, guests: Vec::new(), guest: None, seed: 0x4C41_4221_D0FF_0506 }
    }

    /// The addresses of the lab's machine, with how many bits of each say which network it is in.
    pub fn addresses(&self) -> Vec<(Ipv6Addr, u8)> {
        match self.says {
            Says::Nothing => Vec::new(),
            Says::AskADhcpServer => vec![(ROUTER, 64)],
            Says::Network(network) => vec![(ROUTER, 64), (server_of(network), 64), (ELSEWHERE, 128)],
        }
    }

    /// The guest's address that leads out of its network, and its adapter.
    pub fn guest(&self) -> (Option<Ipv6Addr>, Option<EthernetAddress>) {
        (self.guests.last().copied(), self.guest)
    }

    /// Does what the scenario wants. `own` is the adapter of the lab's machine.
    pub fn take(&mut self, wish: Wish, own: EthernetAddress) -> Done {
        let mut done = Done::default();
        match wish {
            Wish::On(network) => {
                let mut options = network_and_server(network);
                if let Says::Network(before) = self.says
                    && before != network
                {
                    options.push(prefix(before, 64, 0, 0));
                }
                self.says = Says::Network(network);
                done.frames.push(advert(own, ROUTER_SECONDS, 0, &options).frame());
                done.said.push(format!("router6: announces {network}/64"));
            }
            Wish::Dhcp => {
                self.says = Says::AskADhcpServer;
                done.frames.push(advert(own, ROUTER_SECONDS, MANAGED, &[]).frame());
                done.said.push("router6: wants addresses to be asked for".into());
            }
            Wish::Off => {
                let options = match self.says {
                    Says::Network(network) => vec![prefix(network, 64, 0, 0), server(server_of(network), 0)],
                    _ => Vec::new(),
                };
                self.says = Says::Nothing;
                done.frames.push(advert(own, 0, 0, &options).frame());
                done.said.push("router6: is one no more".into());
            }
            Wish::Taken(count) => self.taken = count,
            Wish::Many => {
                done.frames.extend((0..MANY).map(many));
                done.said.push(format!("router6: another router has announced {} networks", MANY * NETWORKS_IN_A_FRAME));
            }
            Wish::Rubbish => {
                done.frames = self.rubbish(own);
                done.said.push(format!("router6: {} frames of rubbish sent", done.frames.len()));
            }
        }
        done
    }

    /// Looks at a frame that the guest has sent, and answers what a router and a neighbour answer.
    pub fn look(&mut self, bytes: &[u8], own: EthernetAddress) -> Done {
        let mut done = Done::default();
        let Some((message, from, guest)) = neighbour_message(bytes) else {
            return done;
        };
        self.guest = Some(guest);
        match message.msg_type() {
            Icmpv6Message::RouterSolicit => {
                let answer = match self.says {
                    Says::Nothing => return done,
                    Says::Network(network) => advert(own, ROUTER_SECONDS, 0, &network_and_server(network)),
                    Says::AskADhcpServer => advert(own, ROUTER_SECONDS, MANAGED, &[]),
                };
                done.frames.push(answer.frame());
                done.said.push("router6: somebody has asked for routers".into());
            }
            // Whoever has no address yet asks whether he can have this one.
            Icmpv6Message::NeighborSolicit if from.is_unspecified() => {
                let wanted = message.target_addr();
                if wanted.is_unicast_link_local() {
                    return done;
                }
                if self.taken > 0 {
                    self.taken -= 1;
                    done.frames.push(has(SOMEBODY, wanted).frame());
                    done.said.push(format!("router6: {wanted} is taken"));
                    return done;
                }
                if self.guests.len() == MOST_GUESTS {
                    self.guests.remove(0);
                }
                self.guests.retain(|known| *known != wanted);
                self.guests.push(wanted);
            }
            _ => {}
        }
        done
    }

    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// Advertisements in which one thing is wrong, and bytes that are nothing.
    fn rubbish(&mut self, own: EthernetAddress) -> Vec<Vec<u8>> {
        let wrong = || vec![prefix(WRONG, 64, VALID_SECONDS, PREFERRED_SECONDS)];
        let good = || advert(own, ROUTER_SECONDS, 0, &wrong());
        let with = |options: &[Vec<u8>]| advert(own, ROUTER_SECONDS, 0, options);
        let mut frames = vec![
            // It has come through a router.
            Message { hops: 254, ..good() }.frame(),
            // Whoever sends it is not on this cable, or nobody.
            Message { from: ELSEWHERE, ..good() }.frame(),
            Message { from: Ipv6Addr::UNSPECIFIED, ..good() }.frame(),
            // An option without a length has no end, and one is longer than all of it.
            with(&[vec![1, 0, 0, 0, 0, 0, 0, 0], wrong().concat()]).frame(),
            with(&[vec![3, 200, 64, 0xC0]]).frame(),
            with(&[wrong()[0][..24].to_vec()]).frame(),
            // What it announces is no network that anybody could have an address of.
            with(&[prefix(ROUTER, 64, u32::MAX, u32::MAX), prefix(EVERYBODY, 64, u32::MAX, u32::MAX)]).frame(),
            with(&[prefix(Ipv6Addr::UNSPECIFIED, 64, u32::MAX, u32::MAX), prefix(Ipv6Addr::LOCALHOST, 64, u32::MAX, u32::MAX)]).frame(),
            with(&[prefix(WRONG, 63, u32::MAX, 1), prefix(WRONG, 65, u32::MAX, 1), prefix(WRONG, 0, u32::MAX, 1), prefix(WRONG, 255, 9, 9)]).frame(),
            with(&[prefix(WRONG, 64, 1, 2)]).frame(),
            // Name servers that are none.
            with(&[server(EVERYBODY, u32::MAX), server(Ipv6Addr::UNSPECIFIED, u32::MAX), server(Ipv6Addr::LOCALHOST, u32::MAX)]).frame(),
        ];
        // The sum is another one.
        let mut frame = good().frame();
        let last = frame.len() - 1;
        frame[last] ^= 1;
        frames.push(frame);
        // It ends in its middle, and says so or does not.
        frames.push(good().frame()[..70].to_vec());
        frames.push(Message { body: good().body[..12].to_vec(), ..good() }.frame());
        // Behind headers that nobody needs, more of them than anybody reads; and as a piece of a packet.
        let nothing = [60, 0, 1, 4, 0, 0, 0, 0];
        for count in [1, 9, 100] {
            let mut headers = nothing.repeat(count);
            headers[(count - 1) * 8] = 58;
            frames.push(good().behind(IpProtocol::Ipv6Opts, &headers));
        }
        frames.push(good().behind(IpProtocol::Ipv6Frag, &[58, 0, 0, 0, 0, 0, 0, 7]));
        // A router sends whoever wants to go to the server somewhere else.
        let mut elsewhere = vec![137, 0, 0, 0, 0, 0, 0, 0];
        for address in [WRONG, ELSEWHERE] {
            elsewhere.extend(address.octets());
        }
        frames.push(Message { own, from: ROUTER, to: EVERYBODY, hops: 255, body: elsewhere }.frame());
        // Somebody says that he has the address that the guest has.
        frames.extend(self.guests.last().map(|&guest| has(SOMEBODY, guest).frame()));
        for number in 0..NOTHING {
            let mut frame = good().frame();
            let begins = if number.is_multiple_of(2) { 14 } else { 54 };
            for byte in &mut frame[begins..] {
                *byte = self.random() as u8;
            }
            if number.is_multiple_of(4) {
                frame[14] = 0x60;
            }
            frames.push(frame);
        }
        frames
    }
}

/// The address of the lab's machine in this network, which is that of the name server.
fn server_of(network: Ipv6Addr) -> Ipv6Addr {
    Ipv6Addr::from(u128::from(network) | 1)
}

/// The bit of an advertisement that has addresses asked for from a DHCP server.
const MANAGED: u8 = 0x80;

/// A message of ICMP, and around it what the frame says.
struct Message {
    own: EthernetAddress,
    from: Ipv6Addr,
    to: Ipv6Addr,
    hops: u8,
    body: Vec<u8>,
}

impl Message {
    fn frame(mut self) -> Vec<u8> {
        // One that is shorter than any message has no place for the sum.
        if self.body.len() >= 8 {
            Icmpv6Packet::new_unchecked(&mut self.body[..]).fill_checksum(&self.from, &self.to);
        }
        self.behind(IpProtocol::Icmpv6, &[])
    }

    /// The same behind other headers, the first of which is of this kind.
    fn behind(&self, first: IpProtocol, headers: &[u8]) -> Vec<u8> {
        let mut body = self.body.clone();
        if !headers.is_empty() {
            Icmpv6Packet::new_unchecked(&mut body[..]).fill_checksum(&self.from, &self.to);
        }
        let payload = [headers, &body].concat();
        let head =
            Ipv6Repr { src_addr: self.from, dst_addr: self.to, next_header: first, payload_len: payload.len(), hop_limit: self.hops };
        // Everybody hears it, as the lowest half of the group's address says.
        let [.., a, b, c, d] = self.to.octets();
        let outside = EthernetRepr {
            src_addr: self.own,
            dst_addr: EthernetAddress([0x33, 0x33, a, b, c, d]),
            ethertype: EthernetProtocol::Ipv6,
        };
        let mut bytes = vec![0; outside.buffer_len() + head.buffer_len() + payload.len()];
        let mut frame = EthernetFrame::new_unchecked(&mut bytes[..]);
        outside.emit(&mut frame);
        head.emit(&mut Ipv6Packet::new_unchecked(frame.payload_mut()));
        frame.payload_mut()[head.buffer_len()..].copy_from_slice(&payload);
        bytes
    }
}

/// An advertisement of the router.
fn advert(own: EthernetAddress, seconds: u16, flags: u8, options: &[Vec<u8>]) -> Message {
    let mut body = vec![134, 0, 0, 0, 64, flags];
    body.extend(seconds.to_be_bytes());
    body.extend([0; 8]);
    // Its adapter, and the longest packet that goes over this cable.
    body.extend([1, 1]);
    body.extend(own.0);
    body.extend([5, 1, 0, 0]);
    body.extend(1500u32.to_be_bytes());
    body.extend(options.concat());
    Message { own, from: ROUTER, to: EVERYBODY, hops: 255, body }
}

/// The option that says what the addresses of a network begin with. Whoever has one is on this cable, and may make it himself.
fn prefix(network: Ipv6Addr, bits: u8, valid: u32, preferred: u32) -> Vec<u8> {
    let mut option = vec![3, 4, bits, 0xC0];
    option.extend(valid.to_be_bytes());
    option.extend(preferred.to_be_bytes());
    option.extend([0; 4]);
    option.extend(network.octets());
    option
}

/// The option that names a name server.
fn server(address: Ipv6Addr, seconds: u32) -> Vec<u8> {
    let mut option = vec![25, 3, 0, 0];
    option.extend(seconds.to_be_bytes());
    option.extend(address.octets());
    option
}

fn network_and_server(network: Ipv6Addr) -> Vec<Vec<u8>> {
    vec![prefix(network, 64, VALID_SECONDS, PREFERRED_SECONDS), server(server_of(network), SERVER_SECONDS)]
}

/// Somebody says to everybody that he has this address.
fn has(who: EthernetAddress, address: Ipv6Addr) -> Message {
    let mut body = vec![136, 0, 0, 0, 0x20, 0, 0, 0];
    body.extend(address.octets());
    body.extend([2, 1]);
    body.extend(who.0);
    Message { own: who, from: address, to: EVERYBODY, hops: 255, body }
}

/// Somebody asks for the adapter of the guest, and says his own, as everybody does before he sends something there. Whoever is
/// not on this cable has the router do it.
pub fn who_has(own: EthernetAddress, from: Ipv6Addr, guest: Ipv6Addr) -> Vec<u8> {
    let is_here = from.is_unicast_link_local() || from.segments()[..4] == guest.segments()[..4];
    let mut group = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 1, 0xff00, 0).octets();
    group[13..].copy_from_slice(&guest.octets()[13..]);
    let mut body = vec![135, 0, 0, 0, 0, 0, 0, 0];
    body.extend(guest.octets());
    body.extend([1, 1]);
    body.extend(own.0);
    Message { own, from: if is_here { from } else { ROUTER }, to: group.into(), hops: 255, body }.frame()
}

const NETWORKS_IN_A_FRAME: u16 = 44;

/// One of the frames of a router that announces more networks than anybody can want.
fn many(number: u16) -> Vec<u8> {
    let network = |at: u16| Ipv6Addr::new(0x2001, 0xdb8, 0xbad, number * NETWORKS_IN_A_FRAME + at, 0, 0, 0, 0);
    let options: Vec<_> = (0..NETWORKS_IN_A_FRAME).map(|at| prefix(network(at), 64, u32::MAX, u32::MAX)).collect();
    let from = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0xbad, number);
    Message { from, ..advert(SOMEBODY, u16::MAX, 0, &options) }.frame()
}

/// What a frame says to neighbours and routers, who has sent it, and from which adapter. `None` for every other frame.
pub fn neighbour_message(bytes: &[u8]) -> Option<(Icmpv6Packet<&[u8]>, Ipv6Addr, EthernetAddress)> {
    let frame = EthernetFrame::new_checked(bytes).ok().filter(|frame| frame.ethertype() == EthernetProtocol::Ipv6)?;
    let guest = frame.src_addr();
    let packet = Ipv6Packet::new_checked(&bytes[EthernetFrame::<&[u8]>::header_len()..]).ok()?;
    let from = packet.src_addr();
    if packet.next_header() != IpProtocol::Icmpv6 {
        return None;
    }
    let message = Icmpv6Packet::new_checked(packet.payload()).ok()?;
    let is_one = matches!(
        message.msg_type(),
        Icmpv6Message::RouterSolicit | Icmpv6Message::RouterAdvert | Icmpv6Message::NeighborSolicit | Icmpv6Message::NeighborAdvert
    );
    is_one.then_some((message, from, guest))
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use duffos_net::firewall::{Firewall, Network};
    use duffos_net::slaac::{Act, Event, Slaac};
    use duffos_net::{IpAddress as Address, Ipv6, Mac};
    use duffos_net::scope::Subnet;
    use duffos_pack::Sha256;
    use smoltcp::iface::{Config, Interface, SocketSet};
    use smoltcp::phy::{Loopback, Medium, TxToken};
    use smoltcp::phy::Device;
    use smoltcp::socket::{tcp, udp};
    use smoltcp::time::Instant;
    use smoltcp::wire::{HardwareAddress, IpCidr};

    use super::*;

    const LAB: EthernetAddress = EthernetAddress([0x02, 0x4C, 0x41, 0x42, 0x00, 0x01]);
    const GUEST: Mac = Mac([0x52, 0x54, 0, 0x12, 0x34, 0x56]);

    /// The system at the other end of the cable, as far as it finds its addresses, with its firewall in front.
    struct Guest {
        slaac: Slaac,
        firewall: Firewall,
        now_ms: u64,
        /// What it would write into its log.
        events: Vec<Event>,
    }

    impl Guest {
        fn new() -> Self {
            let digest = |parts: &[&[u8]]| Sha256::of(&parts.concat());
            let mut slaac = Slaac::new(GUEST, [7; 32], digest);
            slaac.link(true, 0);
            Self { slaac, firewall: Firewall::new(), now_ms: 0, events: Vec::new() }
        }

        /// Lets a time pass, and has the lab answer what the guest says.
        fn passes(&mut self, lab: &mut Six, milliseconds: u64) -> Vec<String> {
            let mut said = Vec::new();
            for _ in 0..milliseconds / 100 {
                self.now_ms += 100;
                while let Some(act) = self.slaac.next(self.now_ms) {
                    match act {
                        Act::Send(frame) => {
                            let done = lab.look(frame.bytes(), LAB);
                            said.extend(done.said);
                            self.hears(done.frames);
                        }
                        Act::Tell(event) => self.events.push(event),
                        Act::Changed => {}
                    }
                }
            }
            said
        }

        fn hears(&mut self, frames: Vec<Vec<u8>>) {
            for frame in frames {
                if self.firewall.incoming(&frame, self.now_ms).passes() {
                    self.slaac.heard(&frame, self.now_ms);
                }
            }
        }

        /// Its addresses that it can use, but for the one of the cable.
        fn addresses(&self) -> Vec<Ipv6Addr> {
            self.slaac.addresses().iter().skip(1).filter(|own| own.is_used()).map(|own| own.address.0.into()).collect()
        }
    }

    fn parse(words: &str) -> Result<Wish> {
        Wish::parse(&words.split(' ').map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn the_steps_are_read() {
        assert_eq!((parse("on").unwrap(), parse("off").unwrap()), (Wish::On(NETWORK), Wish::Off));
        assert_eq!(parse("on fd00:78::").unwrap(), Wish::On(Ipv6Addr::new(0xfd00, 0x78, 0, 0, 0, 0, 0, 0)));
        assert_eq!((parse("taken 2").unwrap(), parse("dhcp").unwrap()), (Wish::Taken(2), Wish::Dhcp));
        for wrong in ["", "on 10.77.0.0", "on fd00::1", "taken", "taken all", "of", "rubbish 5"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_guest_gets_an_address_of_each_network() {
        let (mut lab, mut guest) = (Six::new(), Guest::new());
        // Nobody answers before the lab is a router, and nobody has an address of it.
        assert!(guest.passes(&mut lab, 9000).is_empty());
        assert_eq!((guest.addresses().len(), lab.guest()), (0, (None, Some(EthernetAddress(GUEST.0)))));
        let done = lab.take(Wish::On(NETWORK), LAB);
        assert_eq!(done.said, ["router6: announces 2001:db8:77::/64"]);
        guest.hears(done.frames);
        guest.passes(&mut lab, 1500);
        let first = guest.addresses();
        assert_eq!((first.len(), lab.guest().0), (1, Some(first[0])));
        assert_eq!(first[0].segments()[..4], NETWORK.segments()[..4]);
        assert!(guest.slaac.servers().eq([Ipv6(server_of(NETWORK).octets())]));

        // Another network takes its place, and somebody has the address that the guest wants there.
        lab.take(Wish::Taken(1), LAB);
        let other = Ipv6Addr::new(0xfd00, 0x78, 0, 0, 0, 0, 0, 0);
        guest.hears(lab.take(Wish::On(other), LAB).frames);
        let said = guest.passes(&mut lab, 2500);
        assert!(said.len() == 1 && said[0].ends_with(" is taken"), "{said:?}");
        assert_eq!(guest.addresses().len(), 2);
        let is_preferred: Vec<bool> = guest.slaac.addresses().iter().map(|own| own.is_preferred()).collect();
        assert_eq!(is_preferred, [true, false, true]);

        guest.hears(lab.take(Wish::Off, LAB).frames);
        guest.passes(&mut lab, 200);
        assert!(guest.slaac.router().is_none() && !guest.slaac.leads_out() && lab.addresses().is_empty());
        assert!(matches!(guest.events[..], [Event::Got { .. }, Event::Taken { .. }, Event::Got { .. }, Event::Alone { .. }]));
    }

    #[test]
    fn a_long_packet_is_lost_in_the_tunnel() {
        let own = Ipv6Addr::new(0x2001, 0xdb8, 0x77, 0, 0, 0, 0, 0x50);
        let packet = |from, to, bytes: usize| Message { own: LAB, from, to, hops: 64, body: vec![128; bytes - 40] }.frame();
        for (from, to, bytes, lost) in [
            (own, ELSEWHERE, 1280, None),
            (own, ELSEWHERE, 1281, Some(1281)),
            (ELSEWHERE, own, 1500, Some(1500)),
            (server_of(NETWORK), own, 1500, None),
        ] {
            assert_eq!(lost_in_the_tunnel(&packet(from, to, bytes)), lost, "{from} {to} {bytes}");
        }
        assert_eq!(lost_in_the_tunnel(&[0; 1514]), None);
    }

    #[test]
    fn a_router_can_want_the_guest_to_ask_a_dhcp_server() {
        let (mut lab, mut guest) = (Six::new(), Guest::new());
        lab.take(Wish::Dhcp, LAB);
        assert_eq!(guest.passes(&mut lab, 2000), ["router6: somebody has asked for routers"]);
        assert_eq!(guest.events, [Event::WantsDhcp { router: Ipv6(ROUTER.octets()) }]);
        assert!(guest.addresses().is_empty());
    }

    #[test]
    fn rubbish_changes_nothing() {
        let (mut lab, mut guest) = (Six::new(), Guest::new());
        lab.take(Wish::On(NETWORK), LAB);
        guest.passes(&mut lab, 2500);
        let (addresses, router) = (guest.addresses(), guest.slaac.router());
        let servers: Vec<_> = guest.slaac.servers().collect();
        assert_eq!(addresses.len(), 1);
        guest.hears(lab.take(Wish::Rubbish, LAB).frames);
        guest.passes(&mut lab, 3000);
        assert_eq!((guest.addresses(), guest.slaac.router()), (addresses.clone(), router));
        assert!(guest.slaac.servers().eq(servers));

        // Whoever announces hundreds of networks gets a few of them, and the good one stays.
        let done = lab.take(Wish::Many, LAB);
        assert!(done.frames.iter().all(|frame| frame.len() <= 1514));
        guest.hears(done.frames);
        guest.passes(&mut lab, 3000);
        assert!(guest.addresses().len() == 4 && guest.addresses()[0] == addresses[0]);
        assert_eq!(guest.slaac.router(), router);
        assert_eq!(guest.events.len(), 4);
    }

    /// The stack behind the firewall. What comes through that is still made by others: whatever it is, the stack goes on.
    #[test]
    fn what_comes_through_the_firewall_does_not_bring_the_stack_down() {
        let mut cable = Loopback::new(Medium::Ethernet);
        let mut iface = Interface::new(Config::new(HardwareAddress::Ethernet(EthernetAddress(GUEST.0))), &mut cable, Instant::ZERO);
        let own = Ipv6Addr::new(0x2001, 0xdb8, 0x77, 0, 0, 0, 0, 0x50);
        let link = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0x50);
        iface.update_ip_addrs(|addresses| {
            [link, own].into_iter().for_each(|address| addresses.push(IpCidr::new(address.into(), 64)).unwrap());
        });
        let mut sockets = SocketSet::new(Vec::new());
        let buffer = || udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 4], vec![0; 4096]);
        let mut datagrams = udp::Socket::new(buffer(), buffer());
        datagrams.bind(5000).unwrap();
        sockets.add(datagrams);
        let mut door = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 4096]), tcp::SocketBuffer::new(vec![0; 4096]));
        door.listen(5001).unwrap();
        sockets.add(door);

        let mut firewall = Firewall::new();
        firewall.set_answers_pings(true);
        firewall.set_network(Network::Home, vec![Subnet { address: Address::V6(Ipv6(own.octets())), prefix: 64 }]);
        let mut lab = Six::new();
        lab.guests.push(own);
        let mut good: Vec<Vec<u8>> = lab.take(Wish::On(NETWORK), LAB).frames;
        good.extend(lab.take(Wish::Rubbish, LAB).frames);
        good.push(has(LAB, own).frame());
        for kind in [128, 129, 1, 2, 3, 4, 135, 136, 137, 130, 143, 200] {
            // About something that the guest has sent, as far as there is something of it.
            let mut body = vec![kind, 0, 0, 0, 0, 0, 0, 0, 0x60, 0, 0, 0, 0, 8, 17, 64];
            for address in [own, ROUTER] {
                body.extend(address.octets());
            }
            body.extend([0x13, 0x88, 0, 7, 0, 8, 0, 0]);
            good.push(Message { own: LAB, from: ROUTER, to: own, hops: 255, body }.frame());
        }
        let mut frames: VecDeque<Vec<u8>> = good.iter().cloned().collect();
        // The same with bytes that are others, and with the sum made right again.
        for number in 0..60_000 {
            let mut frame = good[number % good.len()].clone();
            for _ in 0..1 + number % 4 {
                let at = 12 + lab.random() as usize % (frame.len() - 12);
                frame[at] = lab.random() as u8;
            }
            if number % 3 == 0 {
                frame.truncate(54 + lab.random() as usize % (frame.len() - 53));
                let length = (frame.len() - 54) as u16;
                frame[18..20].copy_from_slice(&length.to_be_bytes());
            }
            if frame.len() >= 62 && number % 5 != 0 {
                let [from, to] = [22, 38].map(|at| Ipv6Addr::from(*frame[at..].first_chunk::<16>().unwrap()));
                Icmpv6Packet::new_unchecked(&mut frame[54..]).fill_checksum(&from, &to);
            }
            frames.push_back(frame);
        }
        let (mut passed, mut now_ms) = (0, 0);
        for frame in frames {
            now_ms += 1;
            if firewall.incoming(&frame, now_ms).passes() {
                passed += 1;
                let now = Instant::from_millis(now_ms as i64);
                cable.transmit(now).unwrap().consume(frame.len(), |place| place.copy_from_slice(&frame));
                iface.poll(now, &mut cable, &mut sockets);
                // What it has answered is not to come back to it.
                while cable.receive(now).is_some() {}
            }
        }
        assert!(passed > 1000, "{passed} came through");
    }
}
