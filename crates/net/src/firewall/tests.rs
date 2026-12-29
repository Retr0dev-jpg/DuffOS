use std::vec::Vec;

use super::*;
use crate::addr::Ipv4;

pub(crate) mod six;

const OWN: [u8; 4] = [192, 168, 1, 10];
const ROUTER: [u8; 4] = [192, 168, 1, 1];
const NEIGHBOUR: [u8; 4] = [192, 168, 1, 20];
const SERVER: [u8; 4] = [203, 0, 113, 7];
const STRANGER: [u8; 4] = [198, 51, 100, 66];
/// Another customer of the same provider.
const CUSTOMER: [u8; 4] = [100, 64, 3, 9];
const EVERYBODY: [u8; 4] = [255, 255, 255, 255];

/// A frame for one machine, with what is behind the header of its packet.
fn frame(protocol: u8, from: [u8; 4], to: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::from([0x52, 0x55, 0, 0, 0, 1, 0x52, 0x55, 0, 0, 0, 2, 0x08, 0x00]);
    bytes.extend(packet(protocol, from, to, payload));
    // As short a frame as there is on the cable is filled up.
    bytes.resize(bytes.len().max(60), 0xEE);
    bytes
}

fn packet(protocol: u8, from: [u8; 4], to: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::from([0x45, 0, 0, 0, 0x12, 0x34, 0x40, 0, 64, protocol, 0, 0]);
    bytes[2..4].copy_from_slice(&(20 + payload.len() as u16).to_be_bytes());
    bytes.extend(from);
    bytes.extend(to);
    bytes.extend(payload);
    bytes
}

fn ports(from: u16, to: u16) -> Vec<u8> {
    [from.to_be_bytes(), to.to_be_bytes()].concat()
}

fn udp(from: ([u8; 4], u16), to: ([u8; 4], u16)) -> Vec<u8> {
    frame(17, from.0, to.0, &[ports(from.1, to.1), vec![0, 12, 0, 0, 1, 2, 3, 4]].concat())
}

fn tcp(from: ([u8; 4], u16), to: ([u8; 4], u16), flags: u8) -> Vec<u8> {
    frame(6, from.0, to.0, &[ports(from.1, to.1), vec![0, 0, 0, 1, 0, 0, 0, 2, 0x50, flags, 0x10, 0, 0, 0, 0, 0]].concat())
}

const SYN: u8 = 0x02;
const SYN_ACK: u8 = 0x12;
const ACK: u8 = 0x10;
const RST: u8 = 0x14;
const FIN: u8 = 0x11;

fn icmp(from: [u8; 4], to: [u8; 4], kind: u8, number: u16, more: &[u8]) -> Vec<u8> {
    let [high, low] = number.to_be_bytes();
    frame(1, from, to, &[&[kind, 0, 0, 0, high, low, 0, 1], more].concat())
}

fn at_home() -> Firewall {
    let mut firewall = Firewall::new();
    firewall.set_network(Network::Home, vec![Subnet { address: Ipv4(OWN).into(), prefix: 24 }]);
    firewall.set_answers_pings(true);
    firewall
}

fn in_public() -> Firewall {
    let mut firewall = at_home();
    firewall.network = Network::Public;
    firewall
}

fn port(protocol: Protocol, number: u16, owner: u32, open: Option<(bool, bool)>) -> Port {
    Port { protocol, number, owner, open: open.map(|(local, internet)| Open { local, internet }), hears_both: false }
}

const NOBODY: Option<(bool, bool)> = Some((false, false));
const HOME: Option<(bool, bool)> = Some((true, false));
const ANYBODY: Option<(bool, bool)> = Some((true, true));

#[test]
fn nobody_gets_an_answer_on_a_public_network() {
    let mut firewall = in_public();
    // Whatever the rules say: these ports are open to anybody.
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, ANYBODY), port(Protocol::Udp, 5000, 7, ANYBODY)]);
    for from in [NEIGHBOUR, ROUTER, STRANGER] {
        for (what, bytes) in [
            ("a ping", icmp(from, OWN, 8, 1, b"abc")),
            ("a knock at a program", tcp((from, 40000), (OWN, 5000), SYN)),
            ("a knock at nobody", tcp((from, 40000), (OWN, 22), SYN)),
            ("the middle of no connection", tcp((from, 40000), (OWN, 5000), ACK)),
            ("the end of no connection", tcp((from, 40000), (OWN, 22), FIN)),
            ("nothing at all", tcp((from, 40000), (OWN, 22), 0)),
            ("a datagram for a program", udp((from, 40000), (OWN, 5000))),
            ("a datagram for nobody", udp((from, 40000), (OWN, 9))),
            ("an answer nobody has asked for", icmp(from, OWN, 0, 1, b"abc")),
            ("a question for the time", icmp(from, OWN, 13, 1, &[0; 12])),
            ("another protocol", frame(132, from, OWN, &[0; 12])),
            ("a question who hears a group", frame(2, from, [224, 0, 0, 1], &[0x11, 0, 0, 0, 0, 0, 0, 0])),
        ] {
            assert!(!firewall.incoming(&bytes, 0).passes(), "{what} from {from:?}");
        }
    }
    // Nor would one get out, should the stack have one all the same.
    for bytes in [
        tcp((OWN, 22), (STRANGER, 40000), RST),
        icmp(OWN, STRANGER, 0, 1, b"abc"),
        icmp(OWN, STRANGER, 3, 0, &packet(17, STRANGER, OWN, &[0; 8])),
        frame(2, OWN, [224, 0, 0, 2], &[0; 8]),
    ] {
        assert_eq!(firewall.outgoing(&bytes, 0).why, Some(Why::Silent));
    }
    assert!(firewall.flows.is_empty(), "what comes in makes no line, and neither does an answer");
}

#[test]
fn whoever_knocks_at_a_program_is_told_of() {
    let knock = |protocol, from| Some(Knock { protocol, from: Ipv4(from).into(), from_port: 40000, port: 5000, owner: 7 });
    for (is_home, open, from, passes, is_knock) in [
        (true, HOME, NEIGHBOUR, true, false),
        (true, HOME, STRANGER, false, true),
        (true, HOME, CUSTOMER, false, true),
        (true, ANYBODY, STRANGER, true, false),
        (true, ANYBODY, CUSTOMER, true, false),
        (false, HOME, NEIGHBOUR, false, true),
        (false, ANYBODY, STRANGER, false, true),
        (false, NOBODY, NEIGHBOUR, false, true),
        (false, None, NEIGHBOUR, false, false),
    ] {
        let mut firewall = if is_home { at_home() } else { in_public() };
        firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, open), port(Protocol::Udp, 5000, 7, open)]);
        let what = format!("at home {is_home}, open {open:?}, from {from:?}");
        for (protocol, bytes) in [
            (Protocol::Tcp, tcp((from, 40000), (OWN, 5000), SYN)),
            (Protocol::Udp, udp((from, 40000), (OWN, 5000))),
        ] {
            let judged = firewall.incoming(&bytes, 0);
            assert_eq!(judged.passes(), passes, "{protocol:?} {what}");
            assert_eq!(judged.knock, if is_knock { knock(protocol, from) } else { None }, "{protocol:?} {what}");
        }
    }
    // At home, where nobody has said yes, the stack does not listen, and it says so to whoever knocks. That he
    // was there is to be seen all the same. A datagram has no such answer.
    let mut firewall = at_home();
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, NOBODY), port(Protocol::Udp, 5000, 7, NOBODY)]);
    let judged = firewall.incoming(&tcp((NEIGHBOUR, 40000), (OWN, 5000), SYN), 0);
    assert_eq!((judged.why, judged.knock), (None, knock(Protocol::Tcp, NEIGHBOUR)));
    let judged = firewall.incoming(&udp((NEIGHBOUR, 40000), (OWN, 5000)), 0);
    assert_eq!((judged.why, judged.knock), (Some(Why::Unasked), knock(Protocol::Udp, NEIGHBOUR)));
    // A port that a program has only for what it asks itself is nothing to knock at.
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, None), port(Protocol::Udp, 5000, 7, None)]);
    assert_eq!(firewall.incoming(&tcp((NEIGHBOUR, 40000), (OWN, 5000), SYN), 0), Judged::PASSES);
    assert_eq!(firewall.incoming(&udp((NEIGHBOUR, 40000), (OWN, 5000)), 0), Judged::no(Why::Unasked));
    // Two sockets at one port: one of them is enough.
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, NOBODY), port(Protocol::Tcp, 5000, 7, HOME)]);
    assert_eq!(firewall.incoming(&tcp((NEIGHBOUR, 40000), (OWN, 5000), SYN), 0), Judged::PASSES);
    assert!(!firewall.incoming(&tcp((STRANGER, 40000), (OWN, 5000), SYN), 0).passes());
}

#[test]
fn at_home_a_closed_port_says_that_it_is_closed() {
    let mut firewall = at_home();
    assert_eq!(firewall.incoming(&tcp((NEIGHBOUR, 40000), (OWN, 22), SYN), 0), Judged::PASSES);
    assert_eq!(firewall.outgoing(&tcp((OWN, 22), (NEIGHBOUR, 40000), RST), 0), Judged::PASSES);
    assert!(firewall.flows.is_empty());
}

#[test]
fn a_ping_is_answered_at_home_if_that_is_wished() {
    let mut firewall = at_home();
    let ping = |from, to| icmp(from, to, 8, 1, b"abc");
    assert!(firewall.incoming(&ping(NEIGHBOUR, OWN), 0).passes());
    assert!(firewall.outgoing(&icmp(OWN, NEIGHBOUR, 0, 1, b"abc"), 0).passes());
    // Not to the Internet, and not to somebody who asks everybody at once.
    assert_eq!(firewall.incoming(&ping(STRANGER, OWN), 0).why, Some(Why::Ping));
    for all in [EVERYBODY, [192, 168, 1, 255], [224, 0, 0, 1]] {
        assert!(!firewall.incoming(&ping(NEIGHBOUR, all), 0).passes(), "{all:?}");
    }
    let mut to_all_on_the_cable = ping(NEIGHBOUR, OWN);
    to_all_on_the_cable[..6].fill(0xFF);
    assert!(!firewall.incoming(&to_all_on_the_cable, 0).passes());
    firewall.set_answers_pings(false);
    assert_eq!(firewall.incoming(&ping(NEIGHBOUR, OWN), 0).why, Some(Why::Ping));
}

#[test]
fn the_answer_to_a_ping_of_ones_own_gets_in() {
    for mut firewall in [at_home(), in_public()] {
        let answer = |number| icmp(SERVER, OWN, 0, number, b"abc");
        assert!(!firewall.incoming(&answer(77), 0).passes());
        assert!(firewall.outgoing(&icmp(OWN, SERVER, 8, 77, b"abc"), 1000).passes());
        assert!(firewall.incoming(&answer(77), 1010).passes());
        assert!(!firewall.incoming(&answer(78), 1010).passes());
        assert!(!firewall.incoming(&icmp(STRANGER, OWN, 0, 77, b"abc"), 1010).passes());
    }
}

#[test]
fn a_connection_of_ones_own_works_everywhere() {
    for mut firewall in [at_home(), in_public()] {
        firewall.set_ports(vec![port(Protocol::Tcp, 50000, 7, None)]);
        let (here, there) = ((OWN, 50000), (SERVER, 443));
        assert!(firewall.outgoing(&tcp(here, there, SYN), 0).passes());
        // Whoever is silent for a day has not hung up.
        for (now, flags) in [(10, SYN_ACK), (20, ACK), (86_400_000, ACK), (86_400_010, FIN)] {
            assert_eq!(firewall.incoming(&tcp(there, here, flags), now), Judged::PASSES);
        }
        assert!(firewall.outgoing(&tcp(here, there, FIN), 86_400_020).passes());
        // The last word can get lost, and is asked for again.
        assert!(firewall.incoming(&tcp(there, here, FIN), 86_401_000).passes());
        assert_eq!(firewall.flows.len(), 1);
    }
    // Nobody else gets in by it, nor the same machine from another port or to another one.
    let mut firewall = in_public();
    firewall.outgoing(&tcp((OWN, 50000), (SERVER, 443), SYN), 0);
    for (from, to) in [((STRANGER, 443), (OWN, 50000)), ((SERVER, 444), (OWN, 50000)), ((SERVER, 443), (OWN, 50001))] {
        assert!(!firewall.incoming(&tcp(from, to, ACK), 1).passes(), "{from:?} {to:?}");
    }
    // Nor with a new connection, once this one is over.
    assert!(firewall.outgoing(&tcp((OWN, 50000), (SERVER, 443), RST), 5).passes());
    assert!(!firewall.incoming(&tcp((SERVER, 443), (OWN, 50000), SYN), 6).passes());
    assert!(!firewall.incoming(&tcp((SERVER, 443), (OWN, 50000), ACK), 5 + ANSWER_MS).passes());
    // The next one of one's own from the same port begins anew.
    firewall.outgoing(&tcp((OWN, 50000), (SERVER, 443), SYN), 1000);
    assert!(firewall.incoming(&tcp((SERVER, 443), (OWN, 50000), SYN_ACK), 1010 + ANSWER_MS).passes());
}

/// Anybody can write on a piece of paper that he is the other side and hangs up. Whether that is so, the stack
/// knows, which counts the bytes.
#[test]
fn nobody_cuts_a_connection_from_outside() {
    let mut firewall = in_public();
    firewall.outgoing(&tcp((OWN, 50000), (SERVER, 443), SYN), 0);
    let later = 2 * ANSWER_MS;
    assert!(firewall.incoming(&tcp((SERVER, 443), (OWN, 50000), RST), later).passes());
    assert!(firewall.incoming(&tcp((SERVER, 443), (OWN, 50000), FIN), later).passes());
    assert!(firewall.incoming(&tcp((SERVER, 443), (OWN, 50000), ACK), later + 1).passes());
}

#[test]
fn a_connection_from_somebody_at_home_goes_on_when_the_door_is_closed() {
    let mut firewall = at_home();
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, HOME)]);
    let (here, there) = ((OWN, 5000), (NEIGHBOUR, 40000));
    assert!(firewall.incoming(&tcp(there, here, SYN), 0).passes());
    assert!(firewall.flows.is_empty(), "a knock alone is not written down");
    assert!(firewall.outgoing(&tcp(here, there, SYN_ACK), 1).passes());
    // The program has its connection, and waits for nobody else.
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, None)]);
    assert!(firewall.incoming(&tcp(there, here, SYN), 2).passes(), "the answer was lost, and he knocks again");
    assert!(firewall.incoming(&tcp(there, here, ACK), 3).passes());
}

#[test]
fn an_answer_comes_from_where_something_was_sent_and_not_too_late() {
    for mut firewall in [at_home(), in_public()] {
        firewall.set_ports(vec![port(Protocol::Udp, 50000, 7, None)]);
        assert!(firewall.outgoing(&udp((OWN, 50000), (SERVER, 53)), 1000).passes());
        let mut comes = |from, to, now| firewall.incoming(&udp(from, to), now).passes();
        assert!(comes((SERVER, 53), (OWN, 50000), 1010));
        assert!(comes((SERVER, 53), (OWN, 50000), 1000 + ANSWER_MS - 1));
        assert!(!comes((SERVER, 53), (OWN, 50000), 1000 + ANSWER_MS));
        assert!(!comes((SERVER, 54), (OWN, 50000), 1010));
        assert!(!comes((STRANGER, 53), (OWN, 50000), 1010));
        assert!(!comes((SERVER, 53), (OWN, 50001), 1010));
    }
}

#[test]
fn to_a_question_to_all_anybody_answers_for_a_moment() {
    for to in [EVERYBODY, [192, 168, 1, 255], [239, 255, 255, 250]] {
        let mut firewall = in_public();
        firewall.outgoing(&udp((OWN, 50000), (to, 1900)), 1000);
        assert!(firewall.incoming(&udp((NEIGHBOUR, 1900), (OWN, 50000)), 1000 + ANSWER_OF_ANYBODY_MS - 1).passes(), "{to:?}");
        assert!(!firewall.incoming(&udp((NEIGHBOUR, 1901), (OWN, 50000)), 1001).passes());
        assert!(!firewall.incoming(&udp((NEIGHBOUR, 1900), (OWN, 50000)), 1000 + ANSWER_OF_ANYBODY_MS).passes());
    }
}

#[test]
fn finding_addresses_and_getting_one_always_works() {
    let mut arp = Vec::from([0xFF; 6]);
    arp.extend([0x52, 0x55, 0, 0, 0, 2, 0x08, 0x06, 0, 1, 8, 0, 6, 4, 0, 1]);
    arp.resize(60, 0);
    // Before the computer has an address, and with one; from a server that answers to all or to it alone.
    for mut firewall in [Firewall::new(), in_public(), at_home()] {
        assert_eq!((firewall.incoming(&arp, 0), firewall.outgoing(&arp, 0)), (Judged::PASSES, Judged::PASSES));
        assert!(firewall.outgoing(&udp(([0; 4], 68), (EVERYBODY, 67)), 0).passes());
        for to in [EVERYBODY, OWN] {
            assert!(firewall.incoming(&udp((ROUTER, 67), (to, 68)), 60_000).passes(), "{to:?}");
        }
        // A program that has got hold of this port is one like any other.
        firewall.set_ports(vec![port(Protocol::Udp, 68, 7, HOME)]);
        assert_eq!(firewall.incoming(&udp((ROUTER, 67), (OWN, 68)), 60_000).passes(), firewall.network == Network::Home);
        // And only the server's port stands for it.
        firewall.set_ports(Vec::new());
        assert!(!firewall.incoming(&udp((ROUTER, 68), (OWN, 68)), 60_000).passes());
    }
}

#[test]
fn a_piece_does_not_come_in() {
    let mut firewall = at_home();
    firewall.set_ports(vec![port(Protocol::Udp, 5000, 7, ANYBODY), port(Protocol::Tcp, 5000, 7, ANYBODY)]);
    let whole = [udp((NEIGHBOUR, 40000), (OWN, 5000)), tcp((NEIGHBOUR, 40000), (OWN, 5000), SYN)];
    for bytes in whole {
        assert!(firewall.incoming(&bytes, 0).passes());
        for (at, bits) in [(20, 0x20), (21, 0x01), (20, 0x1F), (21, 0xFF)] {
            let mut piece = bytes.clone();
            piece[at] |= bits;
            assert_eq!(firewall.incoming(&piece, 0).why, Some(Why::Piece));
            assert_eq!(firewall.outgoing(&piece, 0).why, Some(Why::Piece));
        }
    }
}

#[test]
fn nobody_comes_from_an_address_that_nobody_has() {
    let mut firewall = at_home();
    firewall.set_ports(vec![port(Protocol::Udp, 5000, 7, ANYBODY)]);
    for from in [OWN, [127, 0, 0, 1], [0; 4], EVERYBODY, [192, 168, 1, 255], [224, 0, 0, 1]] {
        assert_eq!(firewall.incoming(&udp((from, 40000), (OWN, 5000)), 0).why, Some(Why::Unreadable), "{from:?}");
    }
    // What a computer says to itself does not come over the cable.
    assert!(!firewall.incoming(&udp((NEIGHBOUR, 40000), ([127, 0, 0, 1], 5000)), 0).passes());
}

#[test]
fn a_connection_is_with_one_machine() {
    let mut firewall = at_home();
    firewall.set_ports(vec![port(Protocol::Tcp, 5000, 7, ANYBODY)]);
    for to in [EVERYBODY, [192, 168, 1, 255], [224, 0, 0, 1]] {
        assert!(!firewall.incoming(&tcp((NEIGHBOUR, 40000), (to, 5000), SYN), 0).passes(), "{to:?}");
    }
    let mut to_all_on_the_cable = tcp((NEIGHBOUR, 40000), (OWN, 5000), SYN);
    to_all_on_the_cable[0] = 0xFF;
    assert!(!firewall.incoming(&to_all_on_the_cable, 0).passes());
    // Nor does one go out to all, after which any of them could answer for as long as he likes.
    for to in [EVERYBODY, [192, 168, 1, 255], [224, 0, 0, 1]] {
        assert_eq!(firewall.outgoing(&tcp((OWN, 50000), (to, 80), SYN), 0).why, Some(Why::Useless), "{to:?}");
        assert!(firewall.flows.is_empty());
    }
}

#[test]
fn trouble_is_heard_of_what_was_sent() {
    let mut firewall = in_public();
    firewall.outgoing(&udp((OWN, 50000), (SERVER, 53)), 0);
    firewall.outgoing(&tcp((OWN, 50000), (SERVER, 443), SYN), 0);
    firewall.outgoing(&icmp(OWN, SERVER, 8, 77, &[]), 0);
    let about = |protocol, to, payload: &[u8]| packet(protocol, OWN, to, payload);
    let sent = [
        about(17, SERVER, &[ports(50000, 53), vec![0; 4]].concat()),
        about(6, SERVER, &[ports(50000, 443), vec![0; 4]].concat()),
        about(1, SERVER, &[8, 0, 0, 0, 0, 77, 0, 1]),
    ];
    for quoted in &sent {
        for kind in [3, 11, 12] {
            // A router on the way says so, which nobody has sent anything to.
            assert!(firewall.incoming(&icmp(STRANGER, OWN, kind, 0, quoted), 1).passes());
        }
        // Redirecting is no trouble, and nobody but the router of the network has to say anything about that.
        assert!(!firewall.incoming(&icmp(ROUTER, OWN, 5, 0, quoted), 1).passes());
    }
    for quoted in [
        about(17, STRANGER, &[ports(50000, 53), vec![0; 4]].concat()),
        about(17, SERVER, &[ports(50001, 53), vec![0; 4]].concat()),
        about(6, SERVER, &[ports(50000, 80), vec![0; 4]].concat()),
        about(1, SERVER, &[0, 0, 0, 0, 0, 77, 0, 1]),
        about(132, SERVER, &[0; 8]),
        sent[0][..24].to_vec(),
        Vec::new(),
    ] {
        assert!(!firewall.incoming(&icmp(STRANGER, OWN, 3, 0, &quoted), 1).passes(), "{quoted:?}");
    }
}

/// A program that sends to everything there is. The others, and the system, have their answers all the same, and
/// so have its own connections.
#[test]
fn no_program_pushes_out_what_another_one_waits_for() {
    let mut firewall = in_public();
    firewall.set_ports(vec![
        port(Protocol::Udp, 50001, 1, None),
        port(Protocol::Tcp, 50002, 2, None),
        port(Protocol::Udp, 50002, 2, None),
    ]);
    let other = ((OWN, 50001), (SERVER, 53));
    let (own, connected) = ((OWN, 50002), (SERVER, 443));
    let system = ((OWN, 60000), (SERVER, 53));
    firewall.outgoing(&udp(other.0, other.1), 0);
    firewall.outgoing(&udp(system.0, system.1), 0);
    firewall.outgoing(&tcp(own, connected, SYN), 0);
    for count in 0..5000_u32 {
        let [_, b, c, d] = count.to_be_bytes();
        firewall.outgoing(&udp(own, ([8, b, c, d], 6881)), 1 + u64::from(count));
        assert!(firewall.flows.len() <= 2 + MOST_FLOWS);
    }
    for (from, to) in [(other.1, other.0), (system.1, system.0)] {
        assert!(firewall.incoming(&udp(from, to), 6000).passes(), "{to:?}");
    }
    assert!(firewall.incoming(&tcp(connected, own, SYN_ACK), 6000).passes());
    // Of its own answers those to the last ones come in.
    let from = |count: u32| (Ipv4::from_bits(0x0800_0000 + count).0, 6881);
    assert!(firewall.incoming(&udp(from(4999), own), 6000).passes());
    assert!(firewall.incoming(&udp(from(4999 - MOST_FLOWS as u32 + 2), own), 6000).passes());
    assert!(!firewall.incoming(&udp(from(4900), own), 6000).passes());
}

/// A program can also ask with pings who is there, which carry no sign of whose they are. They are not the system's.
#[test]
fn pings_do_not_push_out_what_the_system_waits_for() {
    let mut firewall = in_public();
    let system = ((OWN, 60000), (SERVER, 53));
    firewall.outgoing(&udp(system.0, system.1), 0);
    for count in 0..1000_u16 {
        let [high, low] = count.to_be_bytes();
        firewall.outgoing(&icmp(OWN, [8, 8, high, low], 8, count, b"abc"), 1 + u64::from(count));
    }
    assert!(firewall.incoming(&udp(system.1, system.0), 1001).passes());
    // And the last ones are answered.
    assert!(firewall.incoming(&icmp([8, 8, 3, 231], OWN, 0, 999, b"abc"), 1001).passes());
    assert!(firewall.flows.len() <= 2 * MOST_FLOWS);
}

/// However many programs have been at it a moment ago: without names, an address and the time nobody gets anywhere.
#[test]
fn the_system_always_has_its_part() {
    let mut firewall = in_public();
    let all = |owners: core::ops::Range<u32>| owners.map(|owner| port(Protocol::Tcp, 50000 + owner as u16, owner, None)).collect::<Vec<_>>();
    // One after the other, each with a connection that is cut when it ends.
    for owner in 1..100 {
        firewall.set_ports(all(owner..owner + 1));
        firewall.outgoing(&tcp((OWN, 50000 + owner as u16), (SERVER, 443), SYN), u64::from(owner));
    }
    let system = ((OWN, 60000), (SERVER, 53));
    firewall.outgoing(&udp(system.0, system.1), 200);
    assert!(firewall.incoming(&udp(system.1, system.0), 201).passes());
    // Nor do those that are gone keep the next one from getting its answer.
    assert!(firewall.incoming(&tcp((SERVER, 443), (OWN, 50099), SYN_ACK), 201).passes());
    // With as many that are all still there the system has its part as well.
    let mut firewall = in_public();
    firewall.set_ports(all(1..100));
    for owner in 1..100 {
        firewall.outgoing(&tcp((OWN, 50000 + owner), (SERVER, 443), SYN), 0);
    }
    firewall.outgoing(&udp(system.0, system.1), 1);
    assert!(firewall.incoming(&udp(system.1, system.0), 2).passes());
    assert_eq!(firewall.flows.len(), MOST_OWNERS + 1);
}

/// Whoever has names looked up without end has the system ask for them. What was answered goes first, so somebody
/// else's question to a slow server stays.
#[test]
fn an_answered_question_of_the_system_goes_first() {
    let mut firewall = in_public();
    let slow = ((OWN, 60000), (SERVER, 53));
    firewall.outgoing(&udp(slow.0, slow.1), 0);
    for count in 0..1000 {
        let port = 10_000 + count;
        firewall.outgoing(&udp((OWN, port), (ROUTER, 53)), 1 + u64::from(count));
        assert!(firewall.incoming(&udp((ROUTER, 53), (OWN, port)), 2 + u64::from(count)).passes());
    }
    assert!(firewall.incoming(&udp(slow.1, slow.0), 1100).passes());
    assert!(firewall.flows.len() <= MOST_FLOWS);
}

#[test]
fn there_is_an_end_to_the_table() {
    let mut firewall = in_public();
    let all = |owners: core::ops::Range<u32>| owners.map(|owner| port(Protocol::Udp, owner as u16, owner, None)).collect::<Vec<_>>();
    firewall.set_ports(all(1..101));
    for owner in 1..101 {
        for to in 0..100 {
            firewall.outgoing(&udp((OWN, owner), ([8, 8, 8, to], 53)), 0);
        }
    }
    assert_eq!(firewall.flows.len(), MOST_OWNERS * MOST_FLOWS);
    // The first ones have kept their part, and the ones after them get one when the others are done with.
    assert!(firewall.incoming(&udp(([8, 8, 8, 99], 53), (OWN, 1)), 1).passes());
    assert!(!firewall.incoming(&udp(([8, 8, 8, 99], 53), (OWN, 100)), 1).passes());
    firewall.outgoing(&udp((OWN, 100), (SERVER, 53)), ANSWER_MS);
    assert!(firewall.incoming(&udp((SERVER, 53), (OWN, 100)), ANSWER_MS).passes());
    // A program that has ended leaves nothing.
    firewall.set_ports(all(100..101));
    assert_eq!(firewall.flows.len(), 1);
}

#[test]
fn an_answer_for_a_program_that_is_gone_is_nobody_elses() {
    let mut firewall = in_public();
    let (udp_here, tcp_here) = ((OWN, 50000), (OWN, 50001));
    let of = |owner| vec![port(Protocol::Udp, 50000, owner, None), port(Protocol::Tcp, 50001, owner, None)];
    firewall.set_ports(of(7));
    firewall.outgoing(&udp(udp_here, (SERVER, 53)), 0);
    firewall.outgoing(&tcp(tcp_here, (SERVER, 443), SYN), 0);
    firewall.set_ports(of(8));
    assert!(!firewall.incoming(&udp((SERVER, 53), udp_here), 1).passes());
    // The connection is still ended in good order, and not begun by the other side.
    assert!(firewall.incoming(&tcp((SERVER, 443), tcp_here, FIN), 1).passes());
    assert!(!firewall.incoming(&tcp((SERVER, 443), tcp_here, SYN), 1).passes());
    // With the cable out it is all over.
    firewall.outgoing(&udp(udp_here, (SERVER, 53)), 2);
    firewall.forget();
    assert!(!firewall.incoming(&udp((SERVER, 53), udp_here), 3).passes());
}

#[test]
fn what_cannot_be_read_does_not_pass() {
    let mut firewall = at_home();
    firewall.set_ports(vec![port(Protocol::Udp, 5000, 7, ANYBODY)]);
    let good = udp((NEIGHBOUR, 40000), (OWN, 5000));
    let mut wrong = |what: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = good.clone();
        change(&mut bytes);
        assert!(!firewall.incoming(&bytes, 0).passes(), "{what}");
    };
    for length in 0..14 + 20 + 12 {
        wrong(&format!("{length} bytes of it"), &|bytes| bytes.truncate(length));
    }
    wrong("version 6 in a frame for version 4", &|bytes| bytes[14] = 0x65);
    wrong("a header of 16 bytes", &|bytes| bytes[14] = 0x44);
    wrong("a header longer than the packet", &|bytes| bytes[14] = 0x4F);
    wrong("a packet longer than the frame", &|bytes| bytes[16] = 4);
    wrong("a packet shorter than its header", &|bytes| bytes[17] = 19);
    wrong("half of the ports", &|bytes| bytes[17] = 22);
    wrong("a datagram without all of its header", &|bytes| bytes[17] = 27);
    wrong("version 4 in a frame for version 6", &|bytes| bytes[12..14].copy_from_slice(&[0x86, 0xDD]));
    wrong("a network within the network", &|bytes| bytes[12..14].copy_from_slice(&[0x81, 0]));
    wrong("half of a segment", &|bytes| bytes[23] = 6);
    // Options in the header move what is behind it.
    let mut bytes = good.clone();
    bytes[14] = 0x46;
    bytes[17] += 4;
    bytes.splice(34..34, [1, 1, 1, 0]);
    assert!(firewall.incoming(&bytes, 0).passes());
    bytes[14] = 0x45;
    assert!(!firewall.incoming(&bytes, 0).passes());
}

/// Whatever is on the cable: frames of chance, and real ones with bytes changed and cut off. Nothing of it stops the
/// judge, and on a public network nothing comes in but answers.
#[test]
fn no_frame_stops_the_judge() {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut chance = |below: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 20) as usize % below
    };
    let addresses = [OWN, ROUTER, NEIGHBOUR, SERVER, STRANGER, EVERYBODY, [192, 168, 1, 255], [224, 0, 0, 1], [127, 0, 0, 1], [0; 4]];
    let numbers = [0, 1, 53, 67, 68, 443, 5000, 5001, 50000, 65535];
    let mut home = at_home();
    let mut public = in_public();
    let (mut passed, mut now) = (0, 0);
    for round in 0..400_000 {
        now += chance(50) as u64;
        let (from, to) = ((addresses[chance(10)], numbers[chance(10)]), (addresses[chance(10)], numbers[chance(10)]));
        let mut bytes = match chance(6) {
            0 => (0..chance(100)).map(|_| chance(256) as u8).collect(),
            1 => udp(from, to),
            2 => tcp(from, to, chance(64) as u8),
            3 => icmp(from.0, to.0, [0, 3, 5, 8, 11, 12, 13][chance(7)], numbers[chance(10)], &packet(17, to.0, from.0, &ports(to.1, from.1))),
            4 => icmp(from.0, to.0, 3, 0, &packet([1, 6, 17][chance(3)], to.0, from.0, &[8, 0, 0, 0, 0, 1, 0, 1])),
            _ => frame(chance(256) as u8, from.0, to.0, &[7; 24]),
        };
        for _ in 0..chance(3) {
            if !bytes.is_empty() {
                let at = chance(bytes.len().min(48));
                bytes[at] = chance(256) as u8;
            }
        }
        if chance(4) == 0 {
            bytes.truncate(chance(bytes.len() + 1));
        }
        if round % 100 == 0 {
            let open = [None, NOBODY, HOME, ANYBODY][chance(4)];
            let ports = vec![port(Protocol::Tcp, 5000, 1 + chance(3) as u32, open), port(Protocol::Udp, 5001, 1 + chance(3) as u32, open)];
            home.set_ports(ports.clone());
            public.set_ports(ports);
        }
        if chance(5) == 0 {
            home.outgoing(&bytes, now);
            public.outgoing(&bytes, now);
            continue;
        }
        let before = public.flows.len();
        let judged = public.incoming(&bytes, now);
        assert_eq!(public.flows.len(), before, "what comes in makes no line");
        if judged.passes() {
            passed += 1;
            assert_eq!(judged.knock, None);
            // It is about finding an address, about getting one, or about something that was sent.
            if let Some(packet) = frame::read(&bytes).unwrap() {
                let is_known = |kind, port| public.flows.iter().any(|flow| (flow.kind, flow.port) == (kind, port));
                assert!(
                    match packet.content {
                        Content::Udp { from, to } => (from, to) == DHCP || is_known(Kind::Udp, to),
                        Content::Tcp { to, .. } => is_known(Kind::Tcp, to),
                        Content::Echo { number, is_answer } => is_answer && is_known(Kind::Echo, number),
                        Content::Trouble { about } => about.is_some_and(|(kind, port, ..)| is_known(kind, port)),
                        Content::Neighbour(_) | Content::Other => false,
                    },
                    "{packet:?}"
                );
            }
        }
        home.incoming(&bytes, now);
    }
    assert!(passed > 1000, "{passed}");
    // Three programs, the system, and the pings.
    assert!(home.flows.len() <= 5 * MOST_FLOWS && public.flows.len() <= 5 * MOST_FLOWS);
}

#[test]
fn it_knows_the_ports_it_was_told() {
    let port = |number, open| Port { protocol: Protocol::Tcp, number, owner: 7, open, hears_both: false };
    let ports = [port(5000, Some(Open::default())), port(50_000, None)];
    let mut firewall = Firewall::new();
    assert!(firewall.has_ports([].into_iter()) && !firewall.has_ports(ports.into_iter()));
    firewall.set_ports(ports.to_vec());
    assert!(firewall.has_ports(ports.into_iter()));
    let now_open = [port(5000, Some(Open::EVERYBODY)), ports[1]];
    assert!(!firewall.has_ports(now_open.into_iter()) && !firewall.has_ports(ports[..1].iter().copied()));
}

#[test]
fn whoever_was_answered_goes_with_the_door() {
    let own = || vec![Subnet { address: Ipv4(OWN).into(), prefix: 24 }];
    let ports = |open| vec![port(Protocol::Udp, 5000, 7, open), port(Protocol::Udp, 50_000, 7, None)];
    // The program has answered two who have come, and has asked a third one from another port.
    let answered = || {
        let mut firewall = at_home();
        firewall.set_ports(ports(ANYBODY));
        for from in [NEIGHBOUR, STRANGER] {
            assert!(firewall.incoming(&udp((from, 40000), (OWN, 5000)), 0).passes());
            assert!(firewall.outgoing(&udp((OWN, 5000), (from, 40000)), 0).passes());
        }
        assert!(firewall.outgoing(&udp((OWN, 50_000), (SERVER, 53)), 0).passes());
        firewall
    };
    let come = |firewall: &mut Firewall| {
        let mut passes = |from, to| firewall.incoming(&udp(from, (OWN, to)), 1000).passes();
        [passes((NEIGHBOUR, 40000), 5000), passes((STRANGER, 40000), 5000), passes((SERVER, 53), 50_000)]
    };
    assert_eq!(come(&mut answered()), [true, true, true]);
    for (open, expected) in [(NOBODY, [false, false, true]), (HOME, [true, false, true])] {
        let mut firewall = answered();
        firewall.set_ports(ports(open));
        assert_eq!(come(&mut firewall), expected, "{open:?}");
    }
    let mut firewall = answered();
    firewall.set_network(Network::Public, own());
    assert_eq!(come(&mut firewall), [false, false, true]);
    // At home again he comes in by the door, and not because he was answered before.
    firewall.set_network(Network::Home, own());
    assert_eq!(come(&mut firewall), [true, true, true]);

    // A program that asks somebody from a port that was never open to him has its answer in any case.
    let mut firewall = at_home();
    firewall.set_ports(ports(HOME));
    assert!(firewall.outgoing(&udp((OWN, 5000), (SERVER, 53)), 0).passes());
    firewall.set_ports(ports(NOBODY));
    firewall.set_network(Network::Public, own());
    assert!(firewall.incoming(&udp((SERVER, 53), (OWN, 5000)), 1000).passes());
}
