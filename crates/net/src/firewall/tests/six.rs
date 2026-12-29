//! The same for the frames of IPv6.

use super::*;
use crate::addr6::Ipv6;
use crate::ndisc::{self, tests as said};

const CABLE: &str = "fe80::5";
const HERE: &str = "2001:db8:77::5";
const GROUP: &str = "ff02::1:ff00:5";
const GATEWAY: &str = "fe80::1";
const BESIDE: &str = "2001:db8:77::9";
const FAR: &str = "2001:db8:99::7";

const TCP: u8 = 6;
const UDP: u8 = 17;
const ICMP: u8 = 58;

fn at(text: &str) -> Ipv6 {
    Ipv6::parse(text).unwrap_or_else(|| panic!("{text}"))
}

fn packet(next: u8, from: &str, to: &str, payload: &[u8]) -> Vec<u8> {
    let length = (payload.len() as u16).to_be_bytes();
    [&[0x60, 0, 0, 0, length[0], length[1], next, 64][..], &at(from).0, &at(to).0, payload].concat()
}

pub(crate) fn frame(next: u8, from: &str, to: &str, payload: &[u8]) -> Vec<u8> {
    let mac: [u8; 6] = if at(to).is_multicast() { [0x33, 0x33, 0, 0, 0, 1] } else { [0x52, 0x55, 0, 0, 0, 1] };
    [&mac[..], &[0x52, 0x55, 0, 0, 0, 2, 0x86, 0xDD], &packet(next, from, to, payload)].concat()
}

fn udp_of(from: u16, to: u16) -> Vec<u8> {
    [ports(from, to), vec![0, 12, 0, 0, 1, 2, 3, 4]].concat()
}

pub(crate) fn tcp_of(from: u16, to: u16, flags: u8) -> Vec<u8> {
    [ports(from, to), vec![0, 0, 0, 1, 0, 0, 0, 2, 0x50, flags, 0x10, 0, 0, 0, 0, 0]].concat()
}

fn udp(from: (&str, u16), to: (&str, u16)) -> Vec<u8> {
    frame(UDP, from.0, to.0, &udp_of(from.1, to.1))
}

fn tcp(from: (&str, u16), to: (&str, u16), flags: u8) -> Vec<u8> {
    frame(TCP, from.0, to.0, &tcp_of(from.1, to.1, flags))
}

fn echo(from: &str, to: &str, kind: u8, number: u16) -> Vec<u8> {
    let [high, low] = number.to_be_bytes();
    frame(ICMP, from, to, &[kind, 0, 0, 0, high, low, 0, 1, 1, 2, 3])
}

fn trouble(kind: u8, from: &str, about: &[u8]) -> Vec<u8> {
    frame(ICMP, from, HERE, &[&[kind, 0, 0, 0, 0, 0, 5, 0], about].concat())
}

/// A message among neighbours: `kind` about `target`.
fn neighbour(kind: u8, from: &str, to: &str, hops: u8, target: &str) -> Vec<u8> {
    said::message(from, to, hops, &[&[kind, 0, 0, 0, 0, 0, 0, 0], &at(target).0[..]].concat())
}

fn in_network(network: Network) -> Firewall {
    let mut firewall = Firewall::new();
    let own = |text: &str| Subnet { address: at(text).into(), prefix: 64 };
    firewall.set_network(network, vec![Subnet { address: Ipv4(OWN).into(), prefix: 24 }, own(CABLE), own(HERE)]);
    firewall.set_answers_pings(true);
    firewall
}

fn with_both(protocol: Protocol, number: u16, owner: u32, open: Option<(bool, bool)>) -> Port {
    Port { hears_both: true, ..port(protocol, number, owner, open) }
}

#[test]
fn nobody_gets_an_answer_on_a_public_network() {
    let mut firewall = in_network(Network::Public);
    firewall.set_ports(vec![with_both(Protocol::Tcp, 5000, 7, ANYBODY), with_both(Protocol::Udp, 5000, 7, ANYBODY)]);
    for from in [BESIDE, GATEWAY, FAR] {
        for (what, bytes) in [
            ("a ping", echo(from, HERE, 128, 1)),
            ("a ping to everybody", echo(from, "ff02::1", 128, 1)),
            ("a knock at a program", tcp((from, 40000), (HERE, 5000), SYN)),
            ("a knock at nobody", tcp((from, 40000), (HERE, 22), SYN)),
            ("a knock over the address of the cable", tcp((from, 40000), (CABLE, 22), SYN)),
            ("the middle of no connection", tcp((from, 40000), (HERE, 5000), ACK)),
            ("a datagram for a program", udp((from, 40000), (HERE, 5000))),
            ("a datagram for nobody", udp((from, 40000), (HERE, 9))),
            ("what a DHCP server would say with four bytes", udp((from, 67), (HERE, 68))),
            ("an answer nobody has asked for", echo(from, HERE, 129, 1)),
            ("trouble with nothing", trouble(1, from, &packet(UDP, HERE, from, &udp_of(5000, 9)))),
            ("another protocol", frame(132, from, HERE, &[0; 24])),
            ("nothing", frame(59, from, HERE, &[])),
            ("a question who hears a group", frame(ICMP, from, "ff02::1", &[130, 0, 0, 0, 0, 0, 0, 0])),
        ] {
            assert!(!firewall.incoming(&bytes, 0).passes(), "{what} from {from}");
        }
    }
    for bytes in [
        tcp((HERE, 22), (FAR, 40000), RST),
        echo(HERE, FAR, 129, 1),
        frame(ICMP, HERE, FAR, &[&[1, 4, 0, 0, 0, 0, 0, 0][..], &packet(UDP, FAR, HERE, &[0; 8])].concat()),
        frame(ICMP, HERE, FAR, &[&[4, 1, 0, 0, 0, 0, 0, 40][..], &packet(60, FAR, HERE, &[0; 8])].concat()),
    ] {
        assert_eq!(firewall.outgoing(&bytes, 0).why, Some(Why::Silent));
    }
    assert!(firewall.flows.is_empty());
}

/// Without these nobody could send this computer anything, so they work everywhere, and only for whoever is on the cable.
#[test]
fn neighbours_and_routers_are_heard_everywhere() {
    let network = said::prefix("2001:db8:77::", 64, 0xC0, 7200, 1800);
    for network_kind in [Network::Home, Network::Public] {
        let mut firewall = in_network(network_kind);
        let mut passes = |bytes: &[u8]| firewall.incoming(bytes, 0).passes();
        for (what, expected, bytes) in [
            ("who has this address", true, neighbour(ndisc::ASKS_WHO_HAS, BESIDE, GROUP, 255, HERE)),
            ("the same, only to this computer", true, neighbour(ndisc::ASKS_WHO_HAS, GATEWAY, HERE, 255, HERE)),
            ("somebody who wants it", true, neighbour(ndisc::ASKS_WHO_HAS, "::", GROUP, 255, HERE)),
            ("the same, only to this computer", false, neighbour(ndisc::ASKS_WHO_HAS, "::", HERE, 255, HERE)),
            ("somebody who has one", true, neighbour(ndisc::HAS, GATEWAY, HERE, 255, GATEWAY)),
            ("somebody who has one and does not say who he is", false, neighbour(ndisc::HAS, "::", HERE, 255, GATEWAY)),
            ("somebody with the address of this computer", false, neighbour(ndisc::HAS, HERE, "ff02::1", 255, HERE)),
            ("somebody from elsewhere", false, neighbour(ndisc::ASKS_WHO_HAS, FAR, HERE, 254, HERE)),
            ("somebody from elsewhere who has an address here", false, neighbour(ndisc::HAS, BESIDE, HERE, 64, GATEWAY)),
            ("a router", true, said::message(GATEWAY, "ff02::1", 255, &[said::router(1800, 0), network.clone()].concat())),
            ("a router from elsewhere", false, said::message(GATEWAY, "ff02::1", 254, &said::router(1800, 0))),
            ("a router that is not on the cable", false, said::message(FAR, HERE, 255, &said::router(1800, 0))),
            ("a router that is this computer", false, said::message(CABLE, "ff02::1", 255, &said::router(1800, 0))),
            ("somebody who looks for routers", false, neighbour(133, BESIDE, "ff02::2", 255, HERE)),
            ("a better way than by the router", false, neighbour(137, GATEWAY, HERE, 255, FAR)),
        ] {
            assert_eq!(passes(&bytes), expected, "{what}, {network_kind:?}");
        }
        // Behind options they are nobody's.
        let inside = &neighbour(ndisc::HAS, GATEWAY, HERE, 255, GATEWAY)[54..];
        let mut hidden = frame(0, GATEWAY, HERE, &[&[ICMP, 0, 5, 2, 0, 0, 1, 0][..], inside].concat());
        hidden[21] = 255;
        assert!(!passes(&hidden));
        for kind in [ndisc::ASKS_WHO_HAS, ndisc::HAS] {
            assert!(firewall.outgoing(&neighbour(kind, HERE, BESIDE, 255, HERE), 0).passes(), "{kind}, {network_kind:?}");
        }
        assert!(firewall.flows.is_empty());
    }
}

#[test]
fn at_home_whoever_may_come_comes() {
    let knock = |protocol, from: &str| Some(Knock { protocol, from: at(from).into(), from_port: 40000, port: 5000, owner: 7 });
    for (hears_both, open, from, passes, is_knock) in [
        (true, HOME, BESIDE, true, false),
        (true, HOME, GATEWAY, true, false),
        (true, HOME, "fd00::9", true, false),
        (true, HOME, FAR, false, true),
        (true, HOME, "2002:c0a8:101::1", false, true),
        (true, ANYBODY, FAR, true, false),
        // A program from before there was IPv6: it could not be told who has come. So nobody has come.
        (false, ANYBODY, BESIDE, false, false),
        (false, ANYBODY, FAR, false, false),
    ] {
        let mut firewall = in_network(Network::Home);
        firewall.set_ports([Protocol::Tcp, Protocol::Udp].map(|protocol| Port { hears_both, ..port(protocol, 5000, 7, open) }).to_vec());
        for (protocol, bytes) in [
            (Protocol::Tcp, tcp((from, 40000), (HERE, 5000), SYN)),
            (Protocol::Udp, udp((from, 40000), (HERE, 5000))),
        ] {
            let judged = firewall.incoming(&bytes, 0);
            assert_eq!(judged.passes(), passes, "{protocol:?} {open:?} from {from}");
            assert_eq!(judged.knock, if is_knock { knock(protocol, from) } else { None }, "{protocol:?} {open:?} from {from}");
        }
    }
    let mut firewall = in_network(Network::Home);
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, NOBODY)]);
    // The stack says itself that these are closed.
    for to in [22, 5000] {
        assert_eq!(firewall.incoming(&tcp((BESIDE, 40000), (HERE, to), SYN), 0), Judged::PASSES, "{to}");
        // To the Internet it says nothing: with IPv6 this computer can be spoken to from everywhere.
        assert_eq!(firewall.incoming(&tcp((FAR, 40000), (HERE, to), SYN), 0).why, Some(Why::Unasked), "{to}");
        // Nor that there is no such connection, which would tell as much. The stack says that at home as well.
        for flags in [ACK, SYN_ACK, FIN, RST, 0] {
            assert_eq!(firewall.incoming(&tcp((FAR, 40000), (HERE, to), flags), 0).why, Some(Why::Unasked), "{flags:#x} to {to}");
            assert!(firewall.incoming(&tcp((BESIDE, 40000), (HERE, to), flags), 0).passes(), "{flags:#x} to {to}");
        }
    }
    assert!(firewall.outgoing(&tcp((HERE, 22), (BESIDE, 40000), RST), 0).passes());
    for (from, expected) in [(BESIDE, true), (GATEWAY, true), (FAR, false)] {
        assert_eq!(firewall.incoming(&echo(from, HERE, 128, 1), 0).passes(), expected, "a ping from {from}");
    }
    assert!(!firewall.incoming(&echo(BESIDE, "ff02::1", 128, 1), 0).passes(), "an answer from each would tell who is there");
    firewall.set_answers_pings(false);
    assert!(!firewall.incoming(&echo(BESIDE, HERE, 128, 1), 0).passes());
}

#[test]
fn an_answer_comes_in_and_so_does_trouble() {
    for network in [Network::Home, Network::Public] {
        let mut firewall = in_network(network);
        firewall.set_ports(vec![port(Protocol::Udp, 50000, 7, None)]);
        let (names, here) = (("2001:db8:77::1", 53), (HERE, 50001));
        assert!(!firewall.incoming(&udp(names, here), 0).passes());
        assert!(firewall.outgoing(&udp(here, names), 0).passes());
        assert!(firewall.outgoing(&tcp((HERE, 50002), (FAR, 443), SYN), 0).passes());
        assert!(firewall.outgoing(&echo(HERE, FAR, 128, 77), 0).passes());
        for (what, expected, bytes) in [
            ("the answer", true, udp(names, here)),
            ("one from another machine", false, udp((BESIDE, 53), here)),
            ("that of the connection", true, tcp((FAR, 443), (HERE, 50002), SYN_ACK)),
            ("that to the ping", true, echo(FAR, HERE, 129, 77)),
            ("one to another ping", false, echo(FAR, HERE, 129, 78)),
            ("a router on the way: it is too long", true, trouble(2, "2001:db8:1::1", &packet(TCP, HERE, FAR, &tcp_of(50002, 443, ACK)))),
            ("nobody is there", true, trouble(1, FAR, &packet(TCP, HERE, FAR, &tcp_of(50002, 443, SYN)[..8]))),
            ("the way was too long", true, trouble(3, FAR, &packet(UDP, HERE, names.0, &udp_of(50001, 53)))),
            ("about the ping", true, trouble(1, FAR, &packet(ICMP, HERE, FAR, &[128, 0, 0, 0, 0, 77, 0, 1]))),
            ("about what nobody has sent", false, trouble(2, FAR, &packet(TCP, HERE, FAR, &tcp_of(50003, 443, ACK)))),
            ("about what cannot be told", false, trouble(2, FAR, &packet(TCP, HERE, FAR, &[0; 7]))),
            ("about a piece", false, trouble(2, FAR, &packet(44, HERE, FAR, &[TCP, 0, 0, 1, 0, 0, 0, 1, 195, 82, 1, 187, 0, 0, 0, 0]))),
            ("another kind of trouble", false, trouble(5, FAR, &packet(TCP, HERE, FAR, &tcp_of(50002, 443, ACK)))),
        ] {
            assert_eq!(firewall.incoming(&bytes, 1).passes(), expected, "{what}, {network:?}");
        }
    }
}

/// The computer gets another address of four bytes: what stands with those of sixteen has nothing to do with that.
#[test]
fn another_address_of_four_bytes_ends_only_what_has_begun_with_it() {
    let mut firewall = in_network(Network::Home);
    firewall.outgoing(&tcp((HERE, 49152), (FAR, 80), SYN), 0);
    firewall.outgoing(&super::tcp((OWN, 49153), ([203, 0, 113, 7], 80), SYN), 0);
    firewall.outgoing(&udp((HERE, 49154), ("ff02::fb", 5353)), 0);
    firewall.outgoing(&super::udp((OWN, 49155), ([255; 4], 5353)), 0);
    firewall.forget_those_of_four();
    assert!(firewall.incoming(&tcp((FAR, 80), (HERE, 49152), SYN | ACK), 1).passes());
    assert!(!firewall.incoming(&super::udp(([203, 0, 113, 7], 5353), (OWN, 49155)), 1).passes());
    assert!(firewall.incoming(&udp((BESIDE, 5353), (HERE, 49154)), 1).passes());
    firewall.forget();
    assert!(!firewall.incoming(&tcp((FAR, 80), (HERE, 49152), SYN | ACK), 1).passes());
}

/// Whoever has asked all with addresses of one kind is not answered by somebody with one of the other.
#[test]
fn a_question_to_all_is_one_to_those_of_a_kind() {
    let mut firewall = in_network(Network::Public);
    firewall.outgoing(&super::udp((OWN, 49155), ([255; 4], 5353)), 0);
    assert!(!firewall.incoming(&udp((BESIDE, 5353), (HERE, 49155)), 1).passes());
    assert!(firewall.incoming(&super::udp(([192, 168, 1, 9], 5353), (OWN, 49155)), 1).passes());
    firewall.outgoing(&udp((HERE, 49154), ("ff02::fb", 5353)), 0);
    assert!(!firewall.incoming(&super::udp(([192, 168, 1, 9], 5353), (OWN, 49154)), 1).passes());
    assert!(firewall.incoming(&udp((BESIDE, 5353), (HERE, 49154)), 1).passes());
}

/// When the last address goes the stack takes the one that every computer has for itself.
#[test]
fn nothing_goes_out_from_an_address_that_nobody_can_answer() {
    let mut firewall = in_network(Network::Home);
    assert!(!firewall.outgoing(&udp(("::1", 49155), (FAR, 53)), 0).passes());
    assert!(!firewall.outgoing(&tcp(("::1", 49155), (FAR, 80), SYN), 0).passes());
    assert!(firewall.outgoing(&udp((HERE, 49155), (FAR, 53)), 0).passes());
}

#[test]
fn what_stands_between_the_header_and_the_rest_has_an_end() {
    let mut firewall = in_network(Network::Home);
    firewall.set_ports(vec![with_both(Protocol::Udp, 5000, 7, ANYBODY)]);
    let datagram = udp_of(40000, 5000);
    let mut judge = |next: u8, front: &[u8]| firewall.incoming(&frame(next, BESIDE, HERE, &[front, &datagram].concat()), 0).why;
    // Options for routers: nothing in them, a mark that a router has to look, twice as long as they need to be.
    for options in [&[UDP, 0, 1, 4, 0, 0, 0, 0][..], &[UDP, 0, 5, 2, 0, 0, 1, 0], &[UDP, 0, 0, 0, 0, 0, 0, 0], &[UDP, 1, 1, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]] {
        assert_eq!(judge(0, options), None, "{options:?}");
    }
    let piece = [UDP, 0, 0, 1, 0, 0, 0, 1];
    for (next, front, why) in [
        (44, &piece[..], Why::Piece),
        // The only piece there is, which has nothing to say for itself.
        (44, &[UDP, 0, 0, 0, 0, 0, 0, 1], Why::Piece),
        (0, &[&[44, 0, 1, 4, 0, 0, 0, 0][..], &piece].concat(), Why::Piece),
        // Options twice, for the one it is for, a way round by other machines, one that is signed, one that is locked.
        (0, &[0, 0, 1, 4, 0, 0, 0, 0, UDP, 0, 1, 4, 0, 0, 0, 0], Why::Useless),
        (60, &[UDP, 0, 1, 4, 0, 0, 0, 0], Why::Useless),
        (43, &[UDP, 0, 0, 1, 0, 0, 0, 0], Why::Useless),
        (51, &[UDP, 0, 0, 0, 0, 0, 0, 0], Why::Useless),
        (50, &[0; 8], Why::Useless),
        // One that asks for an answer if nobody knows it, one that is longer than all of them, all of them longer than there is.
        (0, &[UDP, 0, 0xC2, 4, 0, 0, 0, 0], Why::Useless),
        (0, &[UDP, 0, 1, 5, 0, 0, 0, 0], Why::Unreadable),
        (0, &[UDP, 0, 1, 3, 0, 0, 0, 1], Why::Unreadable),
        (0, &[UDP, 9, 1, 4, 0, 0, 0, 0], Why::Unreadable),
    ] {
        assert_eq!(judge(next, front), Some(why), "{next}: {front:?}");
    }
}

#[test]
fn what_cannot_be_read_does_not_pass() {
    let mut firewall = in_network(Network::Home);
    firewall.set_ports(vec![with_both(Protocol::Udp, 5000, 7, ANYBODY)]);
    let good = udp((BESIDE, 40000), (HERE, 5000));
    assert!(firewall.incoming(&good, 0).passes());
    assert!(firewall.incoming(&[&good[..], &[0xEE; 9]].concat(), 0).passes(), "a frame can be filled up");
    let mut wrong = |what: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = good.clone();
        change(&mut bytes);
        assert!(!firewall.incoming(&bytes, 0).passes(), "{what}");
    };
    for length in 0..good.len() {
        wrong(&format!("{length} bytes of it"), &|bytes| bytes.truncate(length));
    }
    wrong("version 4 in a frame for version 6", &|bytes| bytes[14] = 0x45);
    wrong("a packet longer than the frame", &|bytes| bytes[19] += 1);
    wrong("a datagram without all of its header", &|bytes| bytes[19] = 7);
    wrong("half of a segment", &|bytes| bytes[20] = TCP);
    wrong("a message with nothing in it", &|bytes| (bytes[20], bytes[19]) = (ICMP, 7));
    for (what, from, to) in [
        ("from nobody", "::", HERE),
        ("from this computer", HERE, HERE),
        ("from this computer, as it calls itself", "::1", HERE),
        ("from a group", "ff02::1", HERE),
        ("to this computer, as it calls itself", BESIDE, "::1"),
        ("to nobody", BESIDE, "::"),
        // Who writes a short address like this would be somebody at home, wherever he is.
        ("from a short address", "::ffff:192.168.1.20", HERE),
        ("to a short address", BESIDE, "::ffff:192.168.1.10"),
    ] {
        assert!(!firewall.incoming(&udp((from, 40000), (to, 5000)), 0).passes(), "{what}");
    }
}

/// As for IPv4: whatever comes, the judge answers, and in public nothing comes in but answers and what neighbours say.
#[test]
fn no_frame_stops_the_judge() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut chance = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 20) as usize % below
    };
    let addresses = [HERE, CABLE, GATEWAY, BESIDE, FAR, "ff02::1", GROUP, "::", "::1", "::ffff:192.168.1.10"];
    let numbers = [0, 53, 67, 68, 443, 5000, 5001, 50000];
    let (mut home, mut public) = (in_network(Network::Home), in_network(Network::Public));
    let mut passed = [0; 2];
    for round in 0..300_000 {
        let (from, to) = (addresses[chance(10)], addresses[chance(10)]);
        let (from_port, to_port) = (numbers[chance(8)], numbers[chance(8)]);
        let mut bytes = match chance(6) {
            0 => udp((from, from_port), (to, to_port)),
            1 => tcp((from, from_port), (to, to_port), chance(64) as u8),
            2 => echo(from, to, 128 + chance(2) as u8, to_port),
            3 => trouble(chance(6) as u8, from, &packet([TCP, UDP, ICMP][chance(3)], to, from, &udp_of(to_port, from_port))),
            4 => neighbour(130 + chance(9) as u8, from, to, 255, addresses[chance(10)]),
            _ => frame([0, 43, 44, 50, 51, 59, 60, 135][chance(8)], from, to, &[&[UDP, 0, 1, 4, 0, 0, 0, 0][..], &udp_of(from_port, to_port)].concat()),
        };
        for _ in 0..chance(3) {
            let at = chance(bytes.len().min(80));
            bytes[at] = chance(256) as u8;
        }
        if chance(4) == 0 {
            bytes.truncate(chance(bytes.len() + 1));
        }
        if round % 100 == 0 {
            let open = [None, NOBODY, HOME, ANYBODY][chance(4)];
            let ports = vec![with_both(Protocol::Tcp, 5000, 1, open), port(Protocol::Udp, 5001, 2, open)];
            home.set_ports(ports.clone());
            public.set_ports(ports);
        }
        if chance(5) == 0 {
            home.outgoing(&bytes, round);
            public.outgoing(&bytes, round);
            continue;
        }
        home.incoming(&bytes, round);
        let before = public.flows.len();
        let judged = public.incoming(&bytes, round);
        assert_eq!(public.flows.len(), before, "what comes in makes no line");
        let Ok(Some(packet)) = frame::read(&bytes) else { continue };
        if judged.passes() {
            let is_known = |kind, port| public.flows.iter().any(|flow| (flow.kind, flow.port) == (kind, port));
            let is_neighbour = matches!(packet.content, Content::Neighbour(_));
            passed[usize::from(is_neighbour)] += 1;
            let is_right = match packet.content {
                Content::Udp { to, .. } => is_known(Kind::Udp, to),
                Content::Tcp { to, .. } => is_known(Kind::Tcp, to),
                Content::Echo { number, is_answer } => is_answer && is_known(Kind::Echo, number),
                Content::Trouble { about } => about.is_some_and(|(kind, port, ..)| is_known(kind, port)),
                Content::Neighbour(_) => bytes[21] == 255,
                Content::Other => false,
            };
            assert!(is_right, "{packet:?}");
        }
    }
    assert!(passed.iter().all(|count| *count > 1000), "{passed:?}");
}

/// What is written in one place is read alike in the other: the two must not differ in what a message is.
#[test]
fn what_the_judge_lets_in_the_computer_understands() {
    let mut firewall = in_network(Network::Public);
    for (kind, to) in [(ndisc::ASKS_WHO_HAS, GROUP), (ndisc::HAS, "ff02::1")] {
        let bytes = neighbour(kind, BESIDE, to, 255, HERE);
        assert_eq!((firewall.incoming(&bytes, 0).passes(), ndisc::read(&bytes).is_some()), (true, true), "{kind}");
    }
}
