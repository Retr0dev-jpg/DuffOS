//! Between the stack and the adapter: hands frames from one to the other,
//! and reads in passing what the stack keeps to itself.
//!
//! `smoltcp` asks a [`Device`] for frames and gives it frames to send. It
//! does not let anybody see which neighbours it knows, nor the time to
//! live of an answer to an echo request. Both are in the frames that pass
//! here, so they are read here: [`Seen`] keeps who answered an ARP request, or
//! said by the way that IPv6 has for it that he is there (for `arp`), the answers to echo requests (for `ping`), and the address of the
//! router's adapter, by which a network is known (`whereabouts`). And [`Slaac`] hears what
//! routers and neighbours say about IPv6 (`six`).
//!
//! Every frame passes the firewall here, on its way in and on its way out
//! (`duffos_net::firewall`). What that does not let through the stack never sees, and the cable
//! neither.

use alloc::boxed::Box;
use alloc::vec::Vec;

use duffos_net::firewall::{Firewall, Knock};
use duffos_net::ndisc::{self, Message};
use duffos_net::segments;
use duffos_net::slaac::Slaac;
use duffos_net::{IpAddress, Ipv4, Ipv6, Mac};
use smoltcp::phy::{self, Device, DeviceCapabilities, Medium};
use smoltcp::time::Instant;
use smoltcp::wire::{
    ArpOperation, ArpPacket, ArpRepr, EthernetAddress, EthernetFrame, EthernetProtocol, EthernetRepr, Icmpv4Message,
    Icmpv4Packet, Icmpv6Message, Icmpv6Packet, IpProtocol, Ipv4Packet, Ipv6Packet,
};

use super::adapter::Adapter;
use crate::room;

/// Room for one frame; the adapters' buffers are as large.
const FRAME: usize = 2048;
/// The most bytes of a frame the stack is to build: an Ethernet frame
/// without its checksum.
const MTU: usize = 1514;
/// How many neighbours are remembered. A machine has an address of four bytes and mostly two of sixteen.
const MAX_NEIGHBOURS: usize = 48;
/// How many answers to echo requests wait to be asked for.
const MAX_ECHOES: usize = 8;
/// How many frames are taken at one look. Whoever sends without an end would otherwise have the lock on the network to
/// himself; the next look follows at once.
const MOST_FRAMES: usize = 128;
/// So many different ones who were kept from coming in are remembered until somebody asks for them.
const MOST_KNOCKS: usize = 32;

/// A machine on the cable that the system has heard from.
#[derive(Clone, Copy)]
pub struct Neighbour {
    pub address: IpAddress,
    pub mac: Mac,
    /// When it was last heard from, in milliseconds since the start.
    pub heard_ms: u64,
}

/// An answer to an echo request, as it came off the cable.
#[derive(Clone, Copy)]
pub struct Echo {
    pub from: IpAddress,
    pub ident: u16,
    pub sequence: u16,
    /// How many more routers the answer could have passed.
    pub ttl: u8,
    /// How many bytes the request had carried came back.
    pub bytes: usize,
    /// When it came, in microseconds since the start.
    pub at_us: u64,
}

/// What was read from the frames that passed.
#[derive(Default)]
pub struct Seen {
    neighbours: Vec<Neighbour>,
    echoes: Vec<Echo>,
    /// The address of the router, and that of its adapter once it has said it.
    gateway: Option<Ipv4>,
    router: Option<Mac>,
}

impl Seen {
    /// The router has this address from now on.
    pub fn watch(&mut self, gateway: Option<Ipv4>) {
        if self.gateway != gateway {
            (self.gateway, self.router) = (gateway, None);
        }
    }

    /// The address of the adapter of the router, as it has said it last.
    pub fn router(&self) -> Option<Mac> {
        self.router
    }

    /// Looks at a frame that came in.
    fn look(&mut self, bytes: &[u8], now_us: u64) {
        let Ok(frame) = EthernetFrame::new_checked(bytes) else {
            return;
        };
        match frame.ethertype() {
            EthernetProtocol::Arp => {
                if let Ok(packet) = ArpPacket::new_checked(frame.payload())
                    && let Ok(ArpRepr::EthernetIpv4 {
                        source_hardware_addr,
                        source_protocol_addr,
                        ..
                    }) = ArpRepr::parse(&packet)
                {
                    let address = Ipv4(source_protocol_addr.octets());
                    let mac = Mac(source_hardware_addr.0);
                    // A machine that asks before it has an address says
                    // 0.0.0.0 of itself.
                    if address.is_host() && mac.is_unicast() {
                        if self.gateway == Some(address) {
                            self.router = Some(mac);
                        }
                        self.heard(address.into(), mac, now_us / 1000);
                    }
                }
            }
            EthernetProtocol::Ipv4 => {
                if let Ok(packet) = Ipv4Packet::new_checked(frame.payload())
                    && packet.next_header() == IpProtocol::Icmp
                    && let Ok(icmp) = Icmpv4Packet::new_checked(packet.payload())
                    && icmp.msg_type() == Icmpv4Message::EchoReply
                {
                    self.is_answered(Echo {
                        from: Ipv4(packet.src_addr().octets()).into(),
                        ident: icmp.echo_ident(),
                        sequence: icmp.echo_seq_no(),
                        ttl: packet.hop_limit(),
                        bytes: icmp.data().len(),
                        at_us: now_us,
                    });
                }
            }
            EthernetProtocol::Ipv6 => {
                if let Some(said) = ndisc::read(bytes) {
                    let address = if let Message::Has { address } = said.message { address } else { said.from };
                    // Somebody who asks whether he may take an address says none of himself.
                    if IpAddress::V6(address).is_host() {
                        self.heard(address.into(), said.mac, now_us / 1000);
                    }
                } else if let Ok(packet) = Ipv6Packet::new_checked(frame.payload())
                    && packet.next_header() == IpProtocol::Icmpv6
                    && let Ok(icmp) = Icmpv6Packet::new_checked(packet.payload())
                    && icmp.msg_type() == Icmpv6Message::EchoReply
                {
                    self.is_answered(Echo {
                        from: Ipv6(packet.src_addr().octets()).into(),
                        ident: icmp.echo_ident(),
                        sequence: icmp.echo_seq_no(),
                        ttl: packet.hop_limit(),
                        bytes: icmp.payload().len(),
                        at_us: now_us,
                    });
                }
            }
            _ => {}
        }
    }

    fn is_answered(&mut self, echo: Echo) {
        if self.echoes.len() == MAX_ECHOES {
            self.echoes.remove(0);
        }
        self.echoes.push(echo);
    }

    fn heard(&mut self, address: IpAddress, mac: Mac, now_ms: u64) {
        if let Some(known) = self.neighbours.iter_mut().find(|known| known.address == address) {
            known.mac = mac;
            known.heard_ms = now_ms;
            return;
        }
        if self.neighbours.len() == MAX_NEIGHBOURS {
            // The one that has been silent the longest makes room.
            if let Some(oldest) = (0..self.neighbours.len()).min_by_key(|&index| self.neighbours[index].heard_ms) {
                self.neighbours.remove(oldest);
            }
        }
        self.neighbours.push(Neighbour {
            address,
            mac,
            heard_ms: now_ms,
        });
    }

    /// The neighbours, in the order of their addresses.
    pub fn neighbours(&self) -> Vec<Neighbour> {
        let mut list = self.neighbours.clone();
        list.sort_by_key(|neighbour| neighbour.address);
        list
    }

    /// Takes the answer to the echo request with these two numbers, if it
    /// has come.
    pub fn take_echo(&mut self, ident: u16, sequence: u16) -> Option<Echo> {
        let index = self.echoes.iter().position(|echo| echo.ident == ident && echo.sequence == sequence)?;
        Some(self.echoes.remove(index))
    }

    /// Forgets everything: the cable is out.
    fn forget(&mut self) {
        self.neighbours.clear();
        self.echoes.clear();
        self.router = None;
    }

    /// Forgets what is about addresses of four bytes: the computer has another one of those.
    fn forget_those_of_four(&mut self) {
        let is_six = |address: IpAddress| matches!(address, IpAddress::V6(_));
        self.neighbours.retain(|neighbour| is_six(neighbour.address));
        self.echoes.retain(|echo| is_six(echo.from));
        self.router = None;
    }
}

/// The adapter as the stack sees it.
pub struct Port {
    pub adapter: Box<dyn Adapter>,
    incoming: Box<[u8; FRAME]>,
    outgoing: Box<[u8; FRAME]>,
    pub seen: Seen,
    /// The addresses of IPv6 and the routers for them, if the computer is to have any.
    pub six: Option<Slaac>,
    /// The judge of all frames.
    pub firewall: Firewall,
    /// Who was kept from coming to a program, and how often.
    knocks: Vec<(Knock, u32)>,
    /// How many frames may still be taken at this look.
    left: usize,
    /// Whether there is a cable. Without one nothing is sent, and what
    /// still waits in the adapter is thrown away.
    pub link_up: bool,
    /// The moment of the look that is going on, in microseconds since the
    /// start: frames that come in are stamped with it.
    pub now_us: u64,
    /// Whether a frame was sent or taken since these were last cleared.
    pub sent: bool,
    pub received: bool,
}

impl Port {
    pub fn new(adapter: Box<dyn Adapter>) -> Self {
        Self {
            adapter,
            incoming: Box::new([0; FRAME]),
            outgoing: Box::new([0; FRAME]),
            seen: Seen::default(),
            six: None,
            firewall: Firewall::new(),
            knocks: Vec::new(),
            left: 0,
            link_up: false,
            now_us: 0,
            sent: false,
            received: false,
        }
    }

    /// A look begins at this moment, in microseconds since the start.
    pub fn begin(&mut self, now_us: u64) {
        (self.now_us, self.sent, self.received, self.left) = (now_us, false, false, MOST_FRAMES);
    }

    /// Forgets everything about who is there: the cable is out.
    pub fn forget(&mut self) {
        self.seen.forget();
        self.firewall.forget();
    }

    /// The same where addresses have four bytes: the computer has another one of those, or none. A connection over IPv6 goes on,
    /// and what the other side says next gets in.
    pub fn forget_those_of_four(&mut self) {
        self.seen.forget_those_of_four();
        self.firewall.forget_those_of_four();
    }

    /// Those who were kept from coming in since this was called last.
    pub fn take_knocks(&mut self) -> Vec<(Knock, u32)> {
        core::mem::take(&mut self.knocks)
    }

    fn note(&mut self, knock: Knock) {
        // Whoever knocks again does so from another port.
        let is_it = |known: &Knock| Knock { from_port: 0, ..*known } == Knock { from_port: 0, ..knock };
        if let Some((_, times)) = self.knocks.iter_mut().find(|(known, _)| is_it(known)) {
            *times = times.saturating_add(1);
        } else if self.knocks.len() < MOST_KNOCKS {
            // Of more than that nobody reads all of them.
            let _ = room::push(&mut self.knocks, (knock, 1));
        }
    }

    /// Takes a frame off the cable that the firewall lets in. Returns its length.
    fn take(&mut self) -> Option<usize> {
        while self.left > 0 {
            let length = self.adapter.receive(&mut self.incoming[..])?;
            self.left -= 1;
            crate::random::stir(crate::random::Event::Frame);
            self.received = true;
            let judged = self.firewall.incoming(&self.incoming[..length], self.now_us / 1000);
            if let Some(knock) = judged.knock {
                self.note(knock);
            }
            if judged.passes() {
                self.seen.look(&self.incoming[..length], self.now_us);
                if let Some(six) = &mut self.six {
                    six.heard(&self.incoming[..length], self.now_us / 1000);
                }
                segments::keep_short(&mut self.incoming[..length]);
                return Some(length);
            }
        }
        None
    }

    /// Asks everybody on the cable who has this address. `own` is that of the computer. Whether anybody answers is seen
    /// when the answer passes.
    pub fn ask_who_has(&mut self, address: Ipv4, own: Ipv4) {
        let mac = EthernetAddress(self.adapter.mac().0);
        let question = ArpRepr::EthernetIpv4 {
            operation: ArpOperation::Request,
            source_hardware_addr: mac,
            source_protocol_addr: own.0.into(),
            target_hardware_addr: EthernetAddress([0; 6]),
            target_protocol_addr: address.0.into(),
        };
        let frame = EthernetRepr { src_addr: mac, dst_addr: EthernetAddress::BROADCAST, ethertype: EthernetProtocol::Arp };
        let mut bytes = [0; FRAME];
        let length = frame.buffer_len() + question.buffer_len();
        let mut place = EthernetFrame::new_unchecked(&mut bytes[..length]);
        frame.emit(&mut place);
        question.emit(&mut ArpPacket::new_unchecked(place.payload_mut()));
        if self.adapter.can_transmit() && self.adapter.transmit(&bytes[..length]) {
            self.sent = true;
        }
    }
}

/// A frame that came in.
pub struct Incoming<'a>(&'a [u8]);

impl phy::RxToken for Incoming<'_> {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        f(self.0)
    }
}

/// Room for a frame to send.
pub struct Outgoing<'a> {
    adapter: &'a mut dyn Adapter,
    buffer: &'a mut [u8; FRAME],
    sent: &'a mut bool,
    firewall: &'a mut Firewall,
    now_ms: u64,
}

impl phy::TxToken for Outgoing<'_> {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        let frame = &mut self.buffer[..len.min(FRAME)];
        let result = f(frame);
        segments::keep_short(frame);
        if self.firewall.outgoing(frame, self.now_ms).passes() && self.adapter.transmit(frame) {
            *self.sent = true;
        }
        result
    }
}

impl Device for Port {
    type RxToken<'a>
        = Incoming<'a>
    where
        Self: 'a;
    type TxToken<'a>
        = Outgoing<'a>
    where
        Self: 'a;

    fn receive(&mut self, _timestamp: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        if !self.link_up {
            while self.adapter.receive(&mut self.incoming[..]).is_some() {}
            return None;
        }
        let length = self.take()?;
        Some((
            Incoming(&self.incoming[..length]),
            Outgoing {
                adapter: &mut *self.adapter,
                buffer: &mut self.outgoing,
                sent: &mut self.sent,
                firewall: &mut self.firewall,
                now_ms: self.now_us / 1000,
            },
        ))
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<Self::TxToken<'_>> {
        if !self.link_up || !self.adapter.can_transmit() {
            return None;
        }
        Some(Outgoing {
            adapter: &mut *self.adapter,
            buffer: &mut self.outgoing,
            sent: &mut self.sent,
            firewall: &mut self.firewall,
            now_ms: self.now_us / 1000,
        })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ethernet;
        capabilities.max_transmission_unit = MTU;
        // No more frames in a row than the adapter has room for at once.
        capabilities.max_burst_size = Some(32);
        capabilities
    }
}
