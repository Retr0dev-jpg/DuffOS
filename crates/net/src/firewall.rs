//! The judge of frames: which of them get from the cable to the system, and which get out.
//!
//! Every frame that comes in or goes out is shown to a [`Firewall`], which says whether it passes ([`Judged`]).
//! What a program may reach is decided before, where it asks for it (`duffos_permits::reach`). Here it is about
//! what comes by itself:
//!
//! * Nobody comes in, but to a port for which the kernel has said so ([`Port::open`]), and only on a network that is
//!   at home. On a public one the computer is silent: it answers no ping, and nobody learns whether a port is
//!   closed or whether there is a computer at all. So the answers that the stack would give are held back as well.
//! * What answers somebody here comes in. For that the table of [`Flow`]s has written down to whom something was
//!   sent. **Only what goes out makes such a line**, never what comes in.
//! * Finding addresses on the cable (ARP, and what IPv6 has for it) and getting an address of one's own (from a DHCP server,
//!   or from what a router says) always work. That a router says there is a better way than by itself is not heard.
//! * What is cut into pieces does not come in: only the first piece says to whom it is.
//!
//! The table has an end, and each program has its own part of it ([`MOST_FLOWS`]). A program that sends to a
//! thousand machines forgets the first of them, and no other program loses an answer by it. The system has a part
//! too, whoever else has one, and the pings of all of them together have another.
//!
//! The bytes of a frame come from anybody. They are read here with nothing but lengths that were looked at, and
//! whatever is in them the answer is a [`Judged`]. The checksums are left to the stack: a frame that is damaged
//! changes nothing here.

use alloc::vec::Vec;

use crate::addr6::IpAddress;
use crate::scope::{Scope, Subnet, scope_of_guest};

pub(crate) mod frame;

use frame::{Content, Packet, Talk};

/// How a program talks to another machine: over a connection, or with datagrams.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Protocol {
    Tcp,
    Udp,
}

/// What kind of network the computer is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Network {
    Home,
    /// Also one that nobody has said anything about.
    #[default]
    Public,
}

/// Stands for the system among the numbers of the programs.
pub const SYSTEM: u32 = 0;
/// To so many places a program can have sent something whose answers still get in. What it has sent to
/// longest ago goes first, and a connection only after everything else.
pub const MOST_FLOWS: usize = 64;
/// So many programs have a part of the table, beside the system. There are not as many sockets as that.
const MOST_OWNERS: usize = 32;
/// So long after the last datagram an answer to it gets in.
const ANSWER_MS: u64 = 120_000;
/// So long after a datagram that many machines hear anybody can answer it.
const ANSWER_OF_ANYBODY_MS: u64 = 5_000;
/// The ports of the two sides of DHCP: the server's, and that of who wants an address.
const DHCP: (u16, u16) = (67, 68);

/// A port of this computer that a program has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port {
    pub protocol: Protocol,
    pub number: u16,
    /// The number of the program.
    pub owner: u32,
    /// For whom it is open, if the program waits there for others. `None` for a port that is only there for
    /// what the program has begun itself.
    pub open: Option<Open>,
    /// The program knows what to make of somebody with an address of sixteen bytes. To one that does not nobody comes in who has
    /// one.
    pub hears_both: bool,
}

impl Port {
    /// Whether somebody with such an address can come to the program at all.
    fn hears(&self, from: IpAddress) -> bool {
        self.hears_both || matches!(from, IpAddress::V4(_))
    }
}

/// Who may come in at a port, by where he is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Open {
    pub local: bool,
    pub internet: bool,
}

impl Open {
    pub const EVERYBODY: Open = Open { local: true, internet: true };

    /// Whether it is open to somebody who is there.
    pub fn to(self, scope: Scope) -> bool {
        match scope {
            Scope::Local => self.local,
            Scope::Internet => self.internet,
        }
    }
}

/// Why a frame does not pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is none that can be read, or says something about itself that cannot be.
    Unreadable,
    /// It is a piece of a packet.
    Piece,
    /// It is something that no program here can do anything with.
    Useless,
    /// Nobody here has asked for it.
    Unasked,
    /// It asks whether the computer is there.
    Ping,
    /// It would tell somebody on a public network that the computer is there.
    Silent,
}

/// Somebody who wanted to come in to a program that may not be reached from where he is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Knock {
    pub protocol: Protocol,
    pub from: IpAddress,
    pub from_port: u16,
    /// The port of the program, and its number.
    pub port: u16,
    pub owner: u32,
}

/// What becomes of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Judged {
    /// Why it does not pass. `None` if it does.
    pub why: Option<Why>,
    /// Somebody was kept out with it. That can be with a frame that passes: at home the stack says itself
    /// that the port is closed, because the program is not told to listen.
    pub knock: Option<Knock>,
}

impl Judged {
    const PASSES: Judged = Judged { why: None, knock: None };

    const fn no(why: Why) -> Self {
        Judged { why: Some(why), knock: None }
    }

    pub fn passes(self) -> bool {
        self.why.is_none()
    }
}

/// What a line of the table is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Tcp,
    Udp,
    /// An echo request. Its number stands in the place of the port, and that of the other side is zero.
    Echo,
}

impl Kind {
    fn is_of(self, protocol: Protocol) -> bool {
        matches!((self, protocol), (Kind::Tcp, Protocol::Tcp) | (Kind::Udp, Protocol::Udp))
    }
}

/// Somebody was sent something: what he answers gets in.
#[derive(Clone, Copy, Debug)]
struct Flow {
    kind: Kind,
    owner: u32,
    port: u16,
    /// Nobody in particular if many were sent it at once.
    to: Option<IpAddress>,
    /// It is about addresses of sixteen bytes.
    is_six: bool,
    to_port: u16,
    /// When something was sent there last.
    at_ms: u64,
    /// A connection that was cut from here, or whose program is gone.
    is_cut: bool,
    /// One that this side has ended in good order, and the other.
    has_ended: [bool; 2],
    /// Something has come back.
    is_answered: bool,
}

/// Which of the two sides of a connection has ended it.
const HERE: usize = 0;
const THERE: usize = 1;

impl Flow {
    /// Whether it is about somebody who is there.
    fn is_with(&self, there: IpAddress) -> bool {
        self.to.map_or(self.is_six == is_six(there), |to| to == there)
    }

    /// Nothing more comes of it that somebody waits for. It goes before the others, and until then the other side can
    /// say again what has got lost.
    fn is_over(&self) -> bool {
        match self.kind {
            Kind::Tcp => self.is_cut || self.has_ended == [true, true],
            // The system asks for a name, or for the time, and has its answer. Programs may go on talking.
            Kind::Udp | Kind::Echo => self.owner == SYSTEM && self.is_answered,
        }
    }

    /// Whose part of the table it is in. The number of a ping does not say which program it is from, so they are in the
    /// part of the system, but in one of their own there: whoever sends many of them has the names of the
    /// others not go unanswered.
    fn part(&self) -> (u32, bool) {
        (self.owner, self.kind == Kind::Echo)
    }

    /// Whether it is too long ago. A connection can be silent for days.
    fn is_past(&self, now_ms: u64) -> bool {
        let lasts = match self.kind {
            Kind::Tcp if !self.is_over() => return false,
            _ if self.to.is_none() => ANSWER_OF_ANYBODY_MS,
            _ => ANSWER_MS,
        };
        now_ms.saturating_sub(self.at_ms) >= lasts
    }

    /// What goes first is the least.
    fn worth(&self, now_ms: u64) -> (u8, u64) {
        let kind = match self.kind {
            _ if self.is_past(now_ms) => 0,
            _ if self.is_over() => 1,
            Kind::Udp | Kind::Echo => 2,
            Kind::Tcp => 3,
        };
        (kind, self.at_ms)
    }
}

/// For whom the ports are open to datagrams that nobody has asked for.
struct Doors<'a> {
    network: Network,
    own: &'a [Subnet],
    ports: &'a [Port],
}

impl Doors<'_> {
    /// Whether the other side of this line could send something there without having been sent anything.
    fn are_open_to(&self, flow: &Flow) -> bool {
        let is_it = |port: &&Port| port.protocol == Protocol::Udp && port.number == flow.port && flow.to.is_none_or(|to| port.hears(to));
        let is_open = |open: Open| flow.to.map_or(open != Open::default(), |to| open.to(scope_of_guest(to, self.own)));
        flow.kind == Kind::Udp && self.network == Network::Home && self.ports.iter().filter(is_it).filter_map(|port| port.open).any(is_open)
    }
}

/// Judges the frames of one adapter.
#[derive(Debug, Default)]
pub struct Firewall {
    network: Network,
    answers_pings: bool,
    /// The networks that the computer is in, with its own addresses.
    own: Vec<Subnet>,
    ports: Vec<Port>,
    flows: Vec<Flow>,
}

impl Firewall {
    /// One that lets nobody in: the network is public until somebody says something else.
    pub const fn new() -> Self {
        Self { network: Network::Public, answers_pings: false, own: Vec::new(), ports: Vec::new(), flows: Vec::new() }
    }

    /// Says where the computer is: in which networks, with which addresses, and whether that is at home.
    ///
    /// Whom a program has answered because he was let in comes in no more if the door is closed to him by that.
    pub fn set_network(&mut self, network: Network, own: Vec<Subnet>) {
        let before = (core::mem::replace(&mut self.network, network), core::mem::replace(&mut self.own, own));
        let ports = &self.ports;
        let was = Doors { network: before.0, own: &before.1, ports };
        let is = Doors { network, own: &self.own, ports };
        self.flows.retain(|flow| !was.are_open_to(flow) || is.are_open_to(flow));
    }

    /// Says whether devices at home get an answer to a ping.
    pub fn set_answers_pings(&mut self, on: bool) {
        self.answers_pings = on;
    }

    /// Says which ports the programs have now, all of them. To be called when the rules have changed, and whenever a
    /// program gets a port or gives one back, before anything is sent from there. A port that is not among them is
    /// the system's.
    ///
    /// The port of a socket that a program has closed is among them, with its owner and open to nobody, as long as the
    /// socket still has something to send. Otherwise that would be taken for something of the system, in whose part
    /// of the table a program has no business.
    ///
    /// Answers to a program that has closed its port do not come to the next one that gets it. And whoever could send
    /// datagrams to a port because it was open to him, and was answered, comes in no more when it is open to him no longer:
    /// the answer would let him in for some time yet.
    pub fn set_ports(&mut self, ports: Vec<Port>) {
        let before = core::mem::replace(&mut self.ports, ports);
        let (ports, network, own) = (&self.ports, self.network, &self.own);
        let was = Doors { network, own, ports: &before };
        let is = Doors { network, own, ports };
        self.flows.retain_mut(|flow| {
            let is_its_own = flow.kind == Kind::Echo || owner_of(ports, flow.kind, flow.port) == flow.owner;
            // A connection still says goodbye when its program is gone.
            flow.is_cut |= !is_its_own;
            let is_shut_out = was.are_open_to(flow) && !is.are_open_to(flow);
            is_its_own && !is_shut_out || flow.kind == Kind::Tcp
        });
    }

    /// Whether these are the ports it was told last.
    pub fn has_ports(&self, ports: impl Iterator<Item = Port>) -> bool {
        self.ports.iter().copied().eq(ports)
    }

    /// Forgets to whom something was sent: the cable is out.
    pub fn forget(&mut self) {
        self.flows.clear();
    }

    /// The same where addresses have four bytes: the computer has another one of those. What it has begun with one of sixteen
    /// goes on.
    pub fn forget_those_of_four(&mut self) {
        self.flows.retain(|flow| flow.is_six);
    }

    /// Judges a frame that has come in at this moment, in milliseconds since the start.
    pub fn incoming(&mut self, bytes: &[u8], now_ms: u64) -> Judged {
        let packet = match frame::read(bytes) {
            Ok(Some(packet)) => packet,
            Ok(None) => return Judged::PASSES,
            Err(why) => return Judged::no(why),
        };
        if let Content::Neighbour(talk) = packet.content {
            return if self.is_from_the_cable(talk, &packet) { Judged::PASSES } else { Judged::no(Why::Unreadable) };
        }
        if !self.can_be_from(packet.from) || is_of_this_computer(packet.to) {
            return Judged::no(Why::Unreadable);
        }
        // What is only for one machine is sent to that one, on the cable too. Who sends it to all of them wants an
        // answer from each.
        let is_for_many = packet.is_for_all || packet.to.is_for_many() || self.own.iter().any(|own| own.is_for_all(packet.to));
        let is_at_home = self.network == Network::Home;
        match packet.content {
            Content::Udp { from, to } => self.datagram(&packet, from, to, now_ms),
            Content::Tcp { .. } | Content::Echo { is_answer: false, .. } if is_for_many => Judged::no(Why::Useless),
            Content::Tcp { from, to, begins, ends, .. } => {
                let flow = self.find(Kind::Tcp, to, packet.from, from, now_ms).filter(|flow| !(begins && flow.is_over()));
                if let Some(flow) = flow {
                    // That the other side has cut it is not written down: anybody can say so, and only the stack
                    // knows whether it was the other side.
                    flow.has_ended[THERE] |= ends;
                    return Judged::PASSES;
                }
                if begins {
                    return self.connection(&packet, from, to);
                }
                // At home the stack says that there is no such connection.
                if is_at_home && !self.is_from_afar(packet.from) { Judged::PASSES } else { Judged::no(Why::Unasked) }
            }
            Content::Echo { is_answer: false, .. } => {
                let is_answered = is_at_home && self.answers_pings && scope_of_guest(packet.from, &self.own) == Scope::Local;
                if is_answered { Judged::PASSES } else { Judged::no(Why::Ping) }
            }
            Content::Echo { number, is_answer: true } => self.answer(Kind::Echo, number, packet.from, 0, now_ms),
            // Who reports trouble is any router on the way. It is about something that was sent, or it is made up.
            Content::Trouble { about: Some(about) } => {
                let (kind, port, to, to_port) = about;
                if self.find(kind, port, to, to_port, now_ms).is_some() { Judged::PASSES } else { Judged::no(Why::Unasked) }
            }
            Content::Trouble { about: None } | Content::Neighbour(_) | Content::Other => Judged::no(Why::Useless),
        }
    }

    /// Judges a frame that is about to go out, and writes down to whom it goes.
    pub fn outgoing(&mut self, bytes: &[u8], now_ms: u64) -> Judged {
        let packet = match frame::read(bytes) {
            Ok(Some(packet)) => packet,
            Ok(None) => return Judged::PASSES,
            Err(why) => return Judged::no(why),
        };
        // The stack takes this one if the last address of the computer has gone before the packet.
        if matches!(packet.from, IpAddress::V6(from) if from.is_loopback()) {
            return Judged::no(Why::Useless);
        }
        let is_silent = self.network == Network::Public;
        let is_for_many = packet.to.is_for_many() || self.own.iter().any(|own| own.is_for_all(packet.to));
        let to = (!is_for_many).then_some(packet.to);
        match packet.content {
            // Nobody is connected with all of them. Anybody could answer, for as long as the connection is not over.
            Content::Tcp { .. } if is_for_many => return Judged::no(Why::Useless),
            Content::Udp { from, to: to_port } => self.remember(Kind::Udp, from, &packet, to, to_port, now_ms),
            Content::Echo { number, is_answer: false } => self.remember(Kind::Echo, number, &packet, to, 0, now_ms),
            // A connection of this computer is cut, or somebody who has knocked is told that nobody is there.
            Content::Tcp { from, to, cuts: true, .. } => {
                match self.find(Kind::Tcp, from, packet.to, to, now_ms) {
                    Some(flow) => flow.is_cut = true,
                    None if is_silent => return Judged::no(Why::Silent),
                    None => {}
                }
            }
            Content::Tcp { from, to: to_port, begins, ends, .. } => {
                self.remember(Kind::Tcp, from, &packet, to, to_port, now_ms);
                if let Some(flow) = self.find(Kind::Tcp, from, packet.to, to_port, now_ms) {
                    flow.is_cut = false;
                    flow.has_ended = if begins { [false; 2] } else { [flow.has_ended[HERE] | ends, flow.has_ended[THERE]] };
                }
            }
            // Who has asked for an address gets an answer on a public network too, as with ARP.
            Content::Neighbour(_) => {}
            // An answer to a ping, or that something was not right with what somebody has sent.
            Content::Echo { .. } | Content::Trouble { .. } | Content::Other if is_silent => return Judged::no(Why::Silent),
            Content::Echo { .. } | Content::Trouble { .. } | Content::Other => {}
        }
        Judged::PASSES
    }

    /// Whether somebody else can have sent something from this address: nobody is called like this computer, and
    /// nobody like a group.
    fn can_be_from(&self, address: IpAddress) -> bool {
        !address.is_for_many() && !is_of_this_computer(address) && !self.own.iter().any(|own| own.address.plain() == address || own.is_for_all(address))
    }

    /// Whether one machine on the cable can have said this to another.
    fn is_from_the_cable(&self, talk: Talk, packet: &Packet) -> bool {
        let IpAddress::V6(from) = packet.from else { return false };
        match talk {
            Talk::IsRouter => from.is_link_local() && self.can_be_from(packet.from),
            // Whoever is about to take an address has none yet, and asks all who could have it.
            Talk::AsksWhoHas if from.is_unspecified() => packet.to.is_for_many(),
            Talk::AsksWhoHas | Talk::Has => self.can_be_from(packet.from),
        }
    }

    fn port(&self, protocol: Protocol, number: u16) -> impl Iterator<Item = &Port> + Clone {
        self.ports.iter().filter(move |port| port.protocol == protocol && port.number == number)
    }

    /// Judges a datagram that has come in.
    fn datagram(&mut self, packet: &Packet, from: u16, to: u16, now_ms: u64) -> Judged {
        let is_of_the_system = self.port(Protocol::Udp, to).next().is_none();
        if (from, to) == DHCP && is_of_the_system && matches!(packet.from, IpAddress::V4(_)) {
            return Judged::PASSES;
        }
        let answered = self.answer(Kind::Udp, to, packet.from, from, now_ms);
        if answered.passes() {
            return answered;
        }
        let waits = self.port(Protocol::Udp, to).filter(|port| port.hears(packet.from)).find_map(|port| Some((port.owner, port.open?)));
        let Some((owner, open)) = waits else {
            return answered;
        };
        if self.network == Network::Home && open.to(scope_of_guest(packet.from, &self.own)) {
            return Judged::PASSES;
        }
        let knock = Knock { protocol: Protocol::Udp, from: packet.from, from_port: from, port: to, owner };
        Judged { why: Some(Why::Unasked), knock: Some(knock) }
    }

    /// Judges a wish to be connected with a port here, of somebody who has no connection with it.
    fn connection(&self, packet: &Packet, from: u16, to: u16) -> Judged {
        let scope = scope_of_guest(packet.from, &self.own);
        let is_at_home = self.network == Network::Home;
        // Several sockets can wait at one port. The stack has those that somebody may come to.
        let mut waiting = self.port(Protocol::Tcp, to).filter(|port| port.hears(packet.from)).filter_map(|port| Some((port.owner, port.open?)));
        if is_at_home && waiting.clone().any(|(_, open)| open.to(scope)) {
            return Judged::PASSES;
        }
        let is_heard = self.port(Protocol::Tcp, to).filter_map(|port| port.open).any(|open| open != Open::default());
        let knock = waiting.next().map(|(owner, _)| Knock { protocol: Protocol::Tcp, from: packet.from, from_port: from, port: to, owner });
        // At home the stack says that the port is closed, whether somebody has wanted to wait there or not. It
        // would let him in if it listens for others there.
        let why = (!is_at_home || is_heard || self.is_from_afar(packet.from)).then_some(Why::Unasked);
        Judged { why, knock }
    }

    /// Whether this is somebody on the Internet with an address of IPv6. With that he can speak to this computer itself, and
    /// not only to its router: nothing tells him that a port is closed or that there is no connection, or he would know who
    /// is at home.
    fn is_from_afar(&self, from: IpAddress) -> bool {
        is_six(from) && scope_of_guest(from, &self.own) == Scope::Internet
    }

    /// Judges something that can only be an answer.
    fn answer(&mut self, kind: Kind, port: u16, from: IpAddress, from_port: u16, now_ms: u64) -> Judged {
        match self.find(kind, port, from, from_port, now_ms) {
            Some(flow) => {
                flow.is_answered = true;
                Judged::PASSES
            }
            None => Judged::no(Why::Unasked),
        }
    }

    /// The line about this port here and that one there.
    fn find(&mut self, kind: Kind, port: u16, there: IpAddress, there_port: u16, now_ms: u64) -> Option<&mut Flow> {
        self.flows.iter_mut().find(|flow| {
            (flow.kind, flow.port, flow.to_port) == (kind, port, there_port) && flow.is_with(there) && !flow.is_past(now_ms)
        })
    }

    /// Writes down that something goes there now: `packet`, to `to`, if it is for one machine.
    fn remember(&mut self, kind: Kind, port: u16, packet: &Packet, to: Option<IpAddress>, to_port: u16, now_ms: u64) {
        let (owner, is_six) = (owner_of(&self.ports, kind, port), is_six(packet.to));
        let flow =
            Flow { kind, owner, port, to, is_six, to_port, at_ms: now_ms, is_cut: false, has_ended: [false; 2], is_answered: false };
        let is_it = |known: &Flow| (known.kind, known.port, known.to, known.is_six, known.to_port) == (kind, port, to, is_six, to_port);
        if let Some(known) = self.flows.iter_mut().find(|known| is_it(known)) {
            let before = *known;
            *known = Flow { is_cut: before.is_cut, has_ended: before.has_ended, ..flow };
            return;
        }
        let part = flow.part();
        let count = self.flows.iter().filter(|flow| flow.part() == part).count();
        if count >= MOST_FLOWS {
            let least = self.flows.iter_mut().filter(|flow| flow.part() == part).min_by_key(|flow| flow.worth(now_ms));
            if let Some(least) = least {
                *least = flow;
            }
            return;
        }
        // A program that has nothing in the table yet gets its part of it. Never by taking away what
        // another one waits for: only what is over goes, such as the connections of programs that have ended.
        if count == 0 && owner != SYSTEM && self.owners() >= MOST_OWNERS {
            self.flows.retain(|flow| !flow.is_past(now_ms) && !flow.is_over());
            if self.owners() >= MOST_OWNERS {
                return;
            }
        }
        // Without memory for the line the answer does not come in.
        if self.flows.try_reserve(1).is_ok() {
            self.flows.push(flow);
        }
    }

    /// How many programs have something in the table. The system is none of them.
    fn owners(&self) -> usize {
        let is_first = |(index, flow): &(usize, &Flow)| !self.flows[..*index].iter().any(|other| other.owner == flow.owner);
        self.flows.iter().enumerate().filter(|(_, flow)| flow.owner != SYSTEM).filter(is_first).count()
    }
}

/// Whose a port is. What the programs do not have the system has.
fn owner_of(ports: &[Port], kind: Kind, number: u16) -> u32 {
    ports.iter().find(|port| kind.is_of(port.protocol) && port.number == number).map_or(SYSTEM, |port| port.owner)
}

fn is_six(address: IpAddress) -> bool {
    matches!(address, IpAddress::V6(_))
}

/// Whether this is an address that a computer has for itself, or none: it is never on the cable.
fn is_of_this_computer(address: IpAddress) -> bool {
    match address.plain() {
        IpAddress::V4(address) => address.is_loopback() || address.is_unspecified(),
        IpAddress::V6(address) => address.to_bits() <= 1,
    }
}

#[cfg(test)]
pub(crate) mod tests;
