//! Whoever knocks at the machine from the lab: single frames that are made here, and not by the stack of the lab's
//! machine, so that nothing goes over the cable but what a scenario wants.
//!
//! * `lab knock tcp|udp <port>` and `lab knock ping` send one frame, and say what comes back: `open`, `closed`,
//!   `unreachable`, `answered`, or `no answer`, which means that not one frame did. Each one comes from another port. With
//!   `again` it is the port of the last one: whoever was answered there speaks once more.
//! * `lab heard` says how many frames the guest has sent since this was asked the last time. Finding addresses on the
//!   cable (ARP) and asking for one (DHCP) are not counted: that goes on in every network.
//! * `lab flood <count>` sends so many frames of all kinds, eight thousand a second: requests to connect and
//!   datagrams, from everywhere, pieces of packets, and nonsense. Every other one goes to a port from 5000 to 5002, where
//!   the programs of the scenarios wait, and the others to any port.

use std::net::Ipv4Addr;

use smoltcp::phy::ChecksumCapabilities;
use smoltcp::wire::{
    DHCP_CLIENT_PORT, DHCP_SERVER_PORT, EthernetAddress, EthernetFrame, EthernetProtocol, EthernetRepr, Icmpv4Message,
    Icmpv4Packet, Icmpv4Repr, IpAddress, IpProtocol, Ipv4Packet, Ipv4Repr, TcpControl, TcpPacket, TcpRepr, TcpSeqNumber,
    UdpPacket, UdpRepr,
};

use crate::Result;

/// How long an answer is waited for, in milliseconds.
const PATIENCE_MS: u64 = 3000;
/// How many frames of a flood go out in a millisecond. With many more QEMU throws most of them away, for the adapter has
/// no room for them, and the system never sees them.
const FLOOD_PER_MS: u64 = 8;
/// The first one is knocked with from the port after this.
const PORT_BEFORE: u16 = 33_000;

/// What is knocked with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tcp(u16),
    Udp(u16),
    Ping,
}

/// What a scenario wants of whoever knocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// `is_again`: from the same port as the last time.
    Knock { kind: Kind, from: Ipv4Addr, is_again: bool },
    Heard,
    Flood(u32),
}

impl Wish {
    /// Reads the words behind `lab`. `from` is who knocks, if they do not say so.
    pub fn parse(words: &[String], from: Ipv4Addr) -> Result<Wish> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let (words, from) = match words[..] {
            [ref before @ .., "from", address] => {
                (before.to_vec(), address.parse().map_err(|_| format!("lab: {address:?} is not an address"))?)
            }
            _ => (words, from),
        };
        let (words, is_again) = match words[..] {
            ["knock", ref before @ .., "again"] => ([&["knock"], before].concat(), true),
            _ => (words, false),
        };
        Ok(match words[..] {
            ["knock", "tcp", port] => Wish::Knock { kind: Kind::Tcp(port.parse()?), from, is_again },
            ["knock", "udp", port] => Wish::Knock { kind: Kind::Udp(port.parse()?), from, is_again },
            ["knock", "ping"] => Wish::Knock { kind: Kind::Ping, from, is_again },
            ["heard"] => Wish::Heard,
            ["flood", count] => Wish::Flood(count.parse()?),
            _ => return Err(format!("lab: not understood: {}", words.join(" ")).into()),
        })
    }
}

/// The two ends of what is sent: the lab, and the guest.
#[derive(Clone, Copy)]
pub struct Ends {
    pub own: EthernetAddress,
    pub guest: EthernetAddress,
    pub address: Ipv4Addr,
}

struct Waiting {
    kind: Kind,
    from: Ipv4Addr,
    port: u16,
    since_ms: u64,
}

struct Flood {
    count: u32,
    sent: u32,
    since_ms: u64,
}

/// Whoever knocks.
pub struct Knocks {
    waiting: Option<Waiting>,
    last_port: u16,
    heard: u32,
    flood: Option<Flood>,
    seed: u64,
}

impl Knocks {
    pub fn new() -> Self {
        Self { waiting: None, last_port: PORT_BEFORE, heard: 0, flood: None, seed: 0x4C41_4221_D0FF_0506 }
    }

    /// Whether the next wish can be taken.
    pub fn is_free(&self) -> bool {
        self.waiting.is_none() && self.flood.is_none()
    }

    /// Does what the scenario wants. Returns what there is to say about it, and what is to be sent.
    pub fn take(&mut self, wish: Wish, ends: Ends, now_ms: u64) -> (Option<String>, Option<Vec<u8>>) {
        match wish {
            Wish::Knock { kind, from, is_again } => {
                self.last_port += u16::from(!is_again);
                let port = self.last_port;
                self.waiting = Some(Waiting { kind, from, port, since_ms: now_ms });
                (None, Some(knock(kind, from, port, ends)))
            }
            Wish::Heard => (Some(format!("heard {} from the guest", frames(std::mem::take(&mut self.heard)))), None),
            Wish::Flood(count) => {
                self.flood = Some(Flood { count, sent: 0, since_ms: now_ms });
                (None, None)
            }
        }
    }

    /// Looks at a frame that the guest has sent. Returns what there is to say about it.
    pub fn look(&mut self, bytes: &[u8]) -> Option<String> {
        let frame = EthernetFrame::new_checked(bytes).ok()?;
        if frame.ethertype() == EthernetProtocol::Arp {
            return None;
        }
        let answer = (frame.ethertype() == EthernetProtocol::Ipv4).then(|| self.answer(frame.payload())).flatten();
        if matches!(answer, Some(Answer::Dhcp)) {
            return None;
        }
        self.heard += 1;
        let Some(Answer::To(text)) = answer else {
            return None;
        };
        self.waiting.take().map(|waiting| said(&waiting, &text))
    }

    fn answer(&self, bytes: &[u8]) -> Option<Answer> {
        let packet = Ipv4Packet::new_checked(bytes).ok()?;
        let waiting = self.waiting.as_ref().filter(|waiting| waiting.from == packet.dst_addr());
        match packet.next_header() {
            IpProtocol::Udp => {
                let datagram = UdpPacket::new_checked(packet.payload()).ok()?;
                if (datagram.src_port(), datagram.dst_port()) == (DHCP_CLIENT_PORT, DHCP_SERVER_PORT) {
                    return Some(Answer::Dhcp);
                }
                let waiting = waiting?;
                (waiting.kind == Kind::Udp(datagram.src_port()) && waiting.port == datagram.dst_port())
                    .then(|| Answer::To(format!("answered {:?}", String::from_utf8_lossy(datagram.payload()))))
            }
            IpProtocol::Tcp => {
                let segment = TcpPacket::new_checked(packet.payload()).ok()?;
                let waiting = waiting?;
                (waiting.kind == Kind::Tcp(segment.src_port()) && waiting.port == segment.dst_port())
                    .then(|| Answer::To(if segment.rst() { "closed" } else { "open" }.into()))
            }
            IpProtocol::Icmp => {
                let message = Icmpv4Packet::new_checked(packet.payload()).ok()?;
                let waiting = waiting?;
                match message.msg_type() {
                    Icmpv4Message::EchoReply if waiting.kind == Kind::Ping && message.echo_ident() == waiting.port => {
                        Some(Answer::To("answered".into()))
                    }
                    Icmpv4Message::DstUnreachable => Some(Answer::To("unreachable".into())),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// What is due: that nobody has answered, or the next frames of a flood.
    pub fn poll(&mut self, ends: Ends, now_ms: u64, mut send: impl FnMut(Vec<u8>)) -> Option<String> {
        if let Some(mut flood) = self.flood.take() {
            let due = (now_ms - flood.since_ms).saturating_mul(FLOOD_PER_MS).min(flood.count.into()) as u32;
            for number in flood.sent..due {
                send(self.nonsense(number, ends));
            }
            flood.sent = due;
            if due == flood.count {
                return Some(format!("flood: {} sent", frames(due)));
            }
            self.flood = Some(flood);
            return None;
        }
        let waiting = self.waiting.take_if(|waiting| now_ms >= waiting.since_ms + PATIENCE_MS)?;
        Some(said(&waiting, "no answer"))
    }

    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// A frame of a flood: to one of the ports from 5000 to 5002, where the programs of the scenarios wait, or to any.
    fn nonsense(&mut self, number: u32, ends: Ends) -> Vec<u8> {
        let random = self.random();
        let port = if (number / 4).is_multiple_of(2) { 5000 + number as u16 % 4 } else { (random >> 32) as u16 };
        let from = match random % 3 {
            0 => Ipv4Addr::new(10, 77, 0, 2 + (random >> 8) as u8 % 40),
            1 => Ipv4Addr::from(0x0800_0000 | (random >> 16) as u32 & 0x00FF_FFFF),
            _ => Ipv4Addr::from((random >> 16) as u32),
        };
        let kind = match number % 4 {
            0 => Kind::Udp(port),
            1 | 2 => Kind::Tcp(port),
            _ => Kind::Ping,
        };
        let mut frame = knock(kind, from, (random >> 48) as u16 | 1, ends);
        match number % 16 {
            // Bytes that are nothing.
            3 | 7 => frame.iter_mut().skip(12).for_each(|byte| *byte = self.random() as u8),
            // One that ends in its middle.
            5 => frame.truncate(15 + random as usize % (frame.len() - 15)),
            // Some of its bytes are others.
            9 | 13 => {
                for _ in 0..3 {
                    let at = 14 + self.random() as usize % (frame.len() - 14);
                    frame[at] = self.random() as u8;
                }
            }
            // A piece of a packet.
            11 => frame[20] |= 0x20,
            _ => {}
        }
        frame
    }
}

enum Answer {
    /// Whoever wants an address says so in every network.
    Dhcp,
    To(String),
}

fn frames(count: u32) -> String {
    format!("{count} {}", if count == 1 { "frame" } else { "frames" })
}

fn said(waiting: &Waiting, what: &str) -> String {
    let kind = match waiting.kind {
        Kind::Tcp(port) => format!("tcp {port}"),
        Kind::Udp(port) => format!("udp {port}"),
        Kind::Ping => String::from("ping"),
    };
    format!("knock {kind} from {}: {what}", waiting.from)
}

/// The frame that somebody at `from` knocks with.
fn knock(kind: Kind, from: Ipv4Addr, port: u16, ends: Ends) -> Vec<u8> {
    let checksums = ChecksumCapabilities::default();
    let (source, target) = (IpAddress::Ipv4(from), IpAddress::Ipv4(ends.address));
    let (next_header, body) = match kind {
        Kind::Tcp(to) => {
            let request = TcpRepr {
                src_port: port,
                dst_port: to,
                control: TcpControl::Syn,
                seq_number: TcpSeqNumber(7),
                ack_number: None,
                window_len: 64_000,
                window_scale: None,
                max_seg_size: Some(1460),
                sack_permitted: false,
                sack_ranges: [None; 3],
                timestamp: None,
                payload: &[],
            };
            let mut body = vec![0; request.buffer_len()];
            request.emit(&mut TcpPacket::new_unchecked(&mut body[..]), &source, &target, &checksums);
            (IpProtocol::Tcp, body)
        }
        Kind::Udp(to) => {
            let text = b"anybody there?";
            let ports = UdpRepr { src_port: port, dst_port: to };
            let mut body = vec![0; ports.header_len() + text.len()];
            let mut datagram = UdpPacket::new_unchecked(&mut body[..]);
            ports.emit(&mut datagram, &source, &target, text.len(), |place| place.copy_from_slice(text), &checksums);
            (IpProtocol::Udp, body)
        }
        Kind::Ping => {
            let request = Icmpv4Repr::EchoRequest { ident: port, seq_no: 1, data: b"anybody there?" };
            let mut body = vec![0; request.buffer_len()];
            request.emit(&mut Icmpv4Packet::new_unchecked(&mut body[..]), &checksums);
            (IpProtocol::Icmp, body)
        }
    };
    let head = Ipv4Repr { src_addr: from, dst_addr: ends.address, next_header, payload_len: body.len(), hop_limit: 64 };
    let outside = EthernetRepr { src_addr: ends.own, dst_addr: ends.guest, ethertype: EthernetProtocol::Ipv4 };
    let mut bytes = vec![0; outside.buffer_len() + head.buffer_len() + body.len()];
    let mut frame = EthernetFrame::new_unchecked(&mut bytes[..]);
    outside.emit(&mut frame);
    head.emit(&mut Ipv4Packet::new_unchecked(frame.payload_mut()), &checksums);
    frame.payload_mut()[head.buffer_len()..].copy_from_slice(&body);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAB: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 1);
    const ENDS: Ends = Ends {
        own: EthernetAddress([2, 0, 0, 0, 0, 1]),
        guest: EthernetAddress([2, 0, 0, 0, 0, 2]),
        address: Ipv4Addr::new(10, 77, 0, 50),
    };

    fn parse(words: &str) -> Result<Wish> {
        Wish::parse(&words.split(' ').map(String::from).collect::<Vec<_>>(), LAB)
    }

    #[test]
    fn the_steps_are_read() {
        let knock = |kind, from, is_again| Wish::Knock { kind, from, is_again };
        assert_eq!(parse("knock tcp 5000").unwrap(), knock(Kind::Tcp(5000), LAB, false));
        let elsewhere = Ipv4Addr::new(203, 0, 113, 7);
        assert_eq!(parse("knock udp 53 from 203.0.113.7").unwrap(), knock(Kind::Udp(53), elsewhere, false));
        assert_eq!(parse("knock udp 53 again from 203.0.113.7").unwrap(), knock(Kind::Udp(53), elsewhere, true));
        assert_eq!(parse("knock ping").unwrap(), knock(Kind::Ping, LAB, false));
        assert_eq!((parse("heard").unwrap(), parse("flood 10000").unwrap()), (Wish::Heard, Wish::Flood(10_000)));
        for wrong in ["knock", "knock again", "knock tcp again", "heard again", "knock tcp", "knock tcp 70000", "knock ping from here", "flood", "heard 3"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_comes_back_is_told() {
        let back = Ends { own: ENDS.guest, guest: ENDS.own, address: LAB };
        let mut knocks = Knocks::new();
        let (said, sent) = knocks.take(parse("knock udp 5000").unwrap(), ENDS, 0);
        assert!(said.is_none() && sent.is_some() && !knocks.is_free());
        // Something else that the guest sends is counted, and no answer.
        assert_eq!(knocks.look(&knock(Kind::Udp(53), ENDS.address, 4000, back)), None);
        let answer = knock(Kind::Udp(PORT_BEFORE + 1), ENDS.address, 5000, back);
        assert_eq!(knocks.look(&answer).as_deref(), Some("knock udp 5000 from 10.77.0.1: answered \"anybody there?\""));
        assert_eq!(knocks.take(Wish::Heard, ENDS, 0).0.as_deref(), Some("heard 2 frames from the guest"));
        assert_eq!(knocks.take(Wish::Heard, ENDS, 0).0.as_deref(), Some("heard 0 frames from the guest"));

        // Again from the same port, and then from another one.
        knocks.take(parse("knock udp 5000 again").unwrap(), ENDS, 0);
        assert!(knocks.look(&answer).is_some_and(|said| said.contains("answered")));
        knocks.take(parse("knock udp 5000").unwrap(), ENDS, 0);
        assert_eq!(knocks.look(&answer), None);
        assert!(knocks.poll(ENDS, PATIENCE_MS, |_| ()).is_some());

        knocks.take(parse("knock tcp 5000").unwrap(), ENDS, 100);
        assert_eq!(knocks.poll(ENDS, 100 + PATIENCE_MS - 1, |_| ()), None);
        let said = knocks.poll(ENDS, 100 + PATIENCE_MS, |_| ());
        assert_eq!(said.as_deref(), Some("knock tcp 5000 from 10.77.0.1: no answer"));
        assert!(knocks.is_free());
    }

    #[test]
    fn a_flood_has_as_many_frames_as_it_says() {
        let mut knocks = Knocks::new();
        knocks.take(Wish::Flood(1000), ENDS, 0);
        let mut sent = Vec::new();
        assert_eq!(knocks.poll(ENDS, 50, |frame| sent.push(frame)), None);
        assert_eq!((sent.len(), knocks.is_free()), (400, false));
        let said = knocks.poll(ENDS, 200, |frame| sent.push(frame));
        assert_eq!((said.as_deref(), sent.len()), (Some("flood: 1000 frames sent"), 1000));
        assert!(knocks.is_free());
        assert!(sent.iter().all(|frame| (15..=1514).contains(&frame.len())));
    }
}
