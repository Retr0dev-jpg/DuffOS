//! Between the stack and the adapter: hands frames from one to the other,
//! and reads in passing what the stack keeps to itself.
//!
//! `smoltcp` asks a [`Device`] for frames and gives it frames to send. It
//! does not let anybody see which neighbours it knows, nor the time to
//! live of an answer to an echo request. Both are in the frames that pass
//! here, so they are read here: [`Seen`] keeps who answered an ARP request
//! (for `arp`) and the answers to echo requests (for `ping`).

use alloc::boxed::Box;
use alloc::vec::Vec;

use duffos_net::{Ipv4, Mac};
use smoltcp::phy::{self, Device, DeviceCapabilities, Medium};
use smoltcp::time::Instant;
use smoltcp::wire::{
    ArpPacket, ArpRepr, EthernetFrame, EthernetProtocol, Icmpv4Message, Icmpv4Packet, IpProtocol, Ipv4Packet,
};

use super::adapter::Adapter;

/// Room for one frame; the adapters' buffers are as large.
const FRAME: usize = 2048;
/// The most bytes of a frame the stack is to build: an Ethernet frame
/// without its checksum.
const MTU: usize = 1514;
/// How many neighbours are remembered.
const MAX_NEIGHBOURS: usize = 16;
/// How many answers to echo requests wait to be asked for.
const MAX_ECHOES: usize = 8;

/// A machine on the cable that the system has heard from.
#[derive(Clone, Copy)]
pub struct Neighbour {
    pub address: Ipv4,
    pub mac: Mac,
    /// When it was last heard from, in milliseconds since the start.
    pub heard_ms: u64,
}

/// An answer to an echo request, as it came off the cable.
#[derive(Clone, Copy)]
pub struct Echo {
    pub from: Ipv4,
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
}

impl Seen {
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
                        self.heard(address, mac, now_us / 1000);
                    }
                }
            }
            EthernetProtocol::Ipv4 => {
                if let Ok(packet) = Ipv4Packet::new_checked(frame.payload())
                    && packet.next_header() == IpProtocol::Icmp
                    && let Ok(icmp) = Icmpv4Packet::new_checked(packet.payload())
                    && icmp.msg_type() == Icmpv4Message::EchoReply
                {
                    if self.echoes.len() == MAX_ECHOES {
                        self.echoes.remove(0);
                    }
                    self.echoes.push(Echo {
                        from: Ipv4(packet.src_addr().octets()),
                        ident: icmp.echo_ident(),
                        sequence: icmp.echo_seq_no(),
                        ttl: packet.hop_limit(),
                        bytes: icmp.data().len(),
                        at_us: now_us,
                    });
                }
            }
            _ => {}
        }
    }

    fn heard(&mut self, address: Ipv4, mac: Mac, now_ms: u64) {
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

    /// Forgets everything: the cable is out, or the address has changed.
    pub fn forget(&mut self) {
        self.neighbours.clear();
        self.echoes.clear();
    }
}

/// The adapter as the stack sees it.
pub struct Port {
    pub adapter: Box<dyn Adapter>,
    incoming: Box<[u8; FRAME]>,
    outgoing: Box<[u8; FRAME]>,
    pub seen: Seen,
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
            link_up: false,
            now_us: 0,
            sent: false,
            received: false,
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
}

impl phy::TxToken for Outgoing<'_> {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        let frame = &mut self.buffer[..len.min(FRAME)];
        let result = f(frame);
        if self.adapter.transmit(frame) {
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
        let length = self.adapter.receive(&mut self.incoming[..])?;
        crate::random::stir(crate::random::Event::Frame);
        self.received = true;
        self.seen.look(&self.incoming[..length], self.now_us);
        Some((
            Incoming(&self.incoming[..length]),
            Outgoing {
                adapter: &mut *self.adapter,
                buffer: &mut self.outgoing,
                sent: &mut self.sent,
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
