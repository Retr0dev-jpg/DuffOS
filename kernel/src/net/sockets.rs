//! The network of the programs: their sockets, and the echo requests they
//! send.
//!
//! A socket of a program is a socket of `smoltcp` with a number and an
//! owner. The calls here are what the system calls do: each takes the lock
//! on the network for a moment, does its part, and, where it has to wait,
//! lets go and looks again when the network's task says something has
//! happened. A call that waits ends early when its program is being ended.
//!
//! When a program ends, however it ends, [`close_all`] takes what it had
//! open: its connections are cut (the other side is told with a reset) and
//! its ports are free again.
//!
//! Every socket has a [`Line`]: where it leads, and by which names that was judged. When the rules of the firewall have
//! changed, the task of the network goes over them ([`Net::judged`]) and ends what is not allowed any more
//! ([`Net::cut`]). That a program has closed a socket changes nothing: what waited in it goes on to be sent.
//!
//! A socket that waits for others has a door (`Entry::door`), which says for whom it is open. As long as that is nobody,
//! the stack is not told that anybody listens there: whoever knocks finds a port that is closed, and the program waits.
//! With another word of the user the door opens or closes at once ([`Net::set_door`]). The judge of the frames knows every
//! port that a program has, and whose it is ([`Net::tell_ports`]); in a public network it lets nobody in, wherever the
//! doors are open.
//!
//! A program that knows addresses of sixteen bytes says so when it opens a socket (`Entry::is_both`). To any other one
//! nobody comes who has such an address: it could not be told who that is, and has been made when there was nobody.
//! [`Net::leads_to`] says whether there is a way to an address of either kind; one of them can be there without the other,
//! and what is open with one goes on when the other one goes.
//!
//! What is small here, and said in docs/guide/limitations.md: a listening socket takes
//! one connection at a time, with nobody queued behind it; a datagram
//! carries 1472 bytes at most, and 1232 over IPv6, because the stack does not cut datagrams
//! into pieces; a program has eight sockets at most.

use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use duffos_abi::firewall::{CAME_IN, LOCAL, OPEN_TO_INTERNET, OPEN_TO_LOCAL, WAITS};
use duffos_abi::{ConnectionRecord, Error, NeighbourRecord, PeerRecord, SocketRecord, net as abi, poll};
use duffos_guard::reach::{Name, Open, Protocol, Scope, scope_of, scope_of_guest};
use duffos_net::{IpAddress, Ipv6};
use duffos_net::firewall::{Knock, Port};
use duffos_net::heard::Heard;
use smoltcp::iface::{SocketHandle, SocketSet};
use smoltcp::phy::ChecksumCapabilities;
use smoltcp::socket::{Socket, icmp, tcp, udp};
use smoltcp::time::Duration;
use smoltcp::wire::{Icmpv4Packet, Icmpv4Repr, Icmpv6Packet, Icmpv6Repr, IpEndpoint};

use super::firewall::{Attempt, Program};
use super::names::address_of;
use super::port::Neighbour;
use super::six::{to_v6, to_wire};
use super::whereabouts::Whereabouts;
use super::{Net, WAITERS, firewall, kick, kick_soon, micros, millis, with};
use crate::arch::cpu;
use crate::klog::log_info;
use crate::rights::entrance::Door;
use crate::rights::reach::{Pass, Way};
use crate::room::NoMemory;
use crate::sync::WaitList;
use crate::{random, room, task};

/// How many sockets all programs together can have.
const MAX_ALL: usize = 24;
/// How many there can be with those that the programs have closed and that still have something
/// to say. Each has its buffers, so a program that goes on opening and closing connections
/// would otherwise have the memory of the kernel. A program that wants one more is refused it.
pub(super) const MOST_SOCKETS: usize = 64;
/// The system is not refused its own, which may come on top of those: to ask for names, for an
/// address, for the time, and to give the address back.
pub(super) const OWN_SOCKETS: usize = 4;
/// Room of a connection for what came in and for what is to go out.
const TCP_RECEIVE_BYTES: usize = 32 * 1024;
const TCP_SEND_BYTES: usize = 16 * 1024;
/// Room of a datagram socket: how many datagrams wait, and their bytes.
const UDP_PACKETS: usize = 16;
const UDP_RECEIVE_BYTES: usize = 16 * 1024;
const UDP_SEND_BYTES: usize = 8 * 1024;
/// A connection whose other side has not been heard from for this long
/// while something waits to be acknowledged is taken as broken: one that does
/// not stand yet, and one that does. A machine without room for more, like a
/// printer without paper, says nothing by itself. The stack asks it again after
/// one second, two, four, and in the end once a minute, and two of these
/// questions have to fit in: one can be lost on the way.
const TCP_SILENCE: Duration = Duration::from_secs(30);
const TCP_PATIENCE: Duration = Duration::from_secs(130);
/// The longest a connection is waited for.
const MAX_CONNECT_MS: u64 = 25_000;
/// How long a closed connection may take to end in good order, and how
/// long the last datagrams of a closed socket may take to get out.
const TCP_LEAVE_MS: u64 = 5_000;
const UDP_LEAVE_MS: u64 = 1_000;
/// How long a datagram may wait for the machine in the own network that it is for, or for the router, to say that it is
/// there: it is asked once a second.
const UDP_PATIENCE_MS: u64 = 3_500;
/// The first of the ports that are given out to whoever names none.
const FIRST_PORT: u16 = 49152;
/// A step of a wait.
const STEP_MS: u64 = 20;
/// What an echo request carries, as Windows sends it.
const PING_DATA: [u8; abi::PING_BYTES] = *b"abcdefghijklmnopqrstuvwabcdefghi";
/// And what stands in front of that, for addresses of either kind.
const PING_HEADER: usize = 8;
/// The time to live of an answer the system gives itself.
const OWN_TTL: u8 = 64;

/// A machine and a port of it.
pub type End = (IpAddress, u16);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Tcp,
    Udp,
}

impl Kind {
    fn protocol(self) -> Protocol {
        match self {
            Kind::Tcp => Protocol::Tcp,
            Kind::Udp => Protocol::Udp,
        }
    }
}

/// A socket of a program.
struct Entry {
    id: u32,
    program: u32,
    name: [u8; 28],
    name_len: u8,
    kind: Kind,
    /// Its program knows addresses of sixteen bytes. Nobody who has one comes to it otherwise.
    is_both: bool,
    handle: SocketHandle,
    /// TCP: the port it listens on. UDP: the port it receives on. Zero
    /// while there is none.
    port: u16,
    /// TCP: it waits for a machine to connect, and [`accept`] has not
    /// handed the connection over yet.
    listening: bool,
    /// For whom that port is open, if the program waits there for others, and when that was judged.
    door: Option<Door>,
    /// UDP: who has sent what the program has taken. It may answer them as long as they may come.
    heard: Heard,
    /// UDP: so many bytes have left it, and since when no more have.
    gone: (u64, u64),
    /// TCP: it has been connected at some time.
    was_connected: bool,
    /// TCP: its connection is still being made, and the program comes back to wait for it.
    is_connecting: bool,
    /// Who has to be allowed to go where it leads.
    way: Arc<Way>,
    line: Line,
}

/// Where a socket leads, as the firewall sees it. There is another one for every connection.
struct Line {
    /// No other one gets it before the next start.
    number: u64,
    /// The other end of a connection, or the last place that a datagram was allowed to go to.
    to: Option<End>,
    /// The names of that place that it was judged by, the newest first. None if somebody else has begun it.
    names: Arc<[Name]>,
    /// [`firewall::changes`] when it was judged.
    change: u64,
    /// Somebody else has begun it.
    has_come_in: bool,
    /// Somebody has ended it, and the program is told this: [`Error::Blocked`] if it was the firewall,
    /// [`Error::ConnectionClosed`] if it was the user.
    ended: Option<Error>,
    sent: u64,
    received: u64,
    since_ms: u64,
}

impl Line {
    /// One that leads nowhere yet.
    fn new(number: u64) -> Self {
        Self {
            number,
            to: None,
            names: Arc::default(),
            change: 0,
            has_come_in: false,
            ended: None,
            sent: 0,
            received: 0,
            since_ms: millis(),
        }
    }

    /// It leads there now, which was allowed.
    fn passes(&mut self, to: End, pass: Pass) {
        (self.to, self.names, self.change, self.ended) = (Some(to), pass.names.into(), pass.change, None);
    }
}

/// An echo request that waits for its answer.
struct Ping {
    program: u32,
    name: [u8; 28],
    name_len: u8,
    handle: SocketHandle,
    to: IpAddress,
}

/// A socket no program has any more, which still has something to say on
/// the cable.
struct Leaving {
    handle: SocketHandle,
    how: Left,
    /// Whose it was: the number of the program that the judge of the frames knows.
    owner: u32,
    /// Where that goes, if it goes somewhere. It ends like any other when it is not allowed any more.
    judged: Option<Judged>,
}

enum Left {
    /// A connection that ends in good order, until this moment at most.
    Closing { until_ms: u64 },
    /// A datagram socket with datagrams still to send.
    Draining { until_ms: u64 },
    /// A connection that was cut: gone after the stack has had the looks
    /// it needs to tell the other side.
    Cut { looks: u8 },
}

impl Entry {
    /// Where it leads, for whoever judges that again. Nothing if it was ended already.
    fn judged(&self) -> Option<Judged> {
        let to = self.line.to.filter(|_| self.line.ended.is_none())?;
        Some(Judged {
            number: self.line.number,
            program: self.program,
            way: self.way.clone(),
            to,
            how: if self.line.has_come_in { How::Came(self.port) } else { How::Went(self.line.names.clone()) },
            protocol: self.kind.protocol(),
        })
    }

    /// For whom its port is open. That is nobody if it does not wait for others.
    fn open(&self) -> Open {
        self.door.map(|door| door.open).unwrap_or_default()
    }

    /// The number of its program for the judge of the frames.
    fn owner(&self) -> u32 {
        self.way.own().program().number()
    }

    /// The port it has here, or zero.
    fn local_port(&self, sockets: &SocketSet<'static>) -> u16 {
        match self.kind {
            Kind::Tcp if !self.listening => local_port_of(sockets, self.handle),
            _ => self.port,
        }
    }

    /// What it is doing, as the calls say it. One that listens does so for its program, also where nobody may come.
    fn state(&self, sockets: &SocketSet<'static>) -> u8 {
        match self.kind {
            Kind::Tcp => match state_of(sockets.get::<tcp::Socket>(self.handle)) {
                abi::state::IDLE if self.listening => abi::state::LISTENING,
                state => state,
            },
            Kind::Udp if self.port == 0 => abi::state::IDLE,
            Kind::Udp => abi::state::BOUND,
        }
    }
}

/// The sockets of all programs; part of [`Net`].
pub(super) struct Table {
    entries: Vec<Entry>,
    pings: Vec<Ping>,
    leaving: Vec<Leaving>,
    next_id: u32,
    next_port: u16,
    next_ident: u16,
    next_line: u64,
    /// What the sockets of the programs were like at the last look, as one number.
    seen: u64,
}

/// Whether every datagram there can be has room among those that wait to go out. The stack wants that room
/// in one piece, and there are two of them: behind what waits, and in front of it.
fn takes_a_datagram(socket: &udp::Socket) -> bool {
    socket.can_send() && socket.payload_send_capacity() - socket.send_queue() >= 2 * abi::MAX_DATAGRAM
}

fn tcp_socket() -> Result<tcp::Socket<'static>, Error> {
    let buffer = |bytes| room::zeros(bytes).map(tcp::SocketBuffer::new).map_err(|_| Error::NoMemory);
    let mut socket = tcp::Socket::new(buffer(TCP_RECEIVE_BYTES)?, buffer(TCP_SEND_BYTES)?);
    socket.set_timeout(Some(TCP_SILENCE));
    Ok(socket)
}

/// A socket for datagrams, with room for `packets` of them, of so many bytes together, on the way
/// in and on the way out.
pub(super) fn udp_socket(packets: usize, [receive, send]: [usize; 2]) -> Result<udp::Socket<'static>, Error> {
    let packets = || vec![udp::PacketMetadata::EMPTY; packets];
    let buffer = |bytes| room::zeros(bytes).map(|bytes| udp::PacketBuffer::new(packets(), bytes)).map_err(|_| Error::NoMemory);
    Ok(udp::Socket::new(buffer(receive)?, buffer(send)?))
}

fn name_of(name: &str) -> ([u8; 28], u8) {
    let mut bytes = [0u8; 28];
    let mut length = name.len().min(bytes.len());
    while !name.is_char_boundary(length) {
        length -= 1;
    }
    bytes[..length].copy_from_slice(&name.as_bytes()[..length]);
    (bytes, length as u8)
}

fn end_of(endpoint: IpEndpoint) -> End {
    (address_of(endpoint.addr), endpoint.port)
}

fn is_six(address: IpAddress) -> bool {
    matches!(address, IpAddress::V6(_))
}

/// The most bytes that a datagram to this address carries.
fn most_bytes_to(address: IpAddress) -> usize {
    if is_six(address) { abi::MAX_DATAGRAM_SIX } else { abi::MAX_DATAGRAM }
}

/// Whether a datagram can be sent there at all: to one machine, or to many.
fn takes_datagrams(address: IpAddress) -> bool {
    match address {
        IpAddress::V4(address) => !address.is_unspecified(),
        IpAddress::V6(address) => !address.is_unspecified() && !address.is_loopback(),
    }
}

/// Whether a socket of the stack has this port: one for connections, or
/// one for datagrams.
fn port_taken(sockets: &SocketSet<'static>, port: u16, connections: bool, datagrams: bool) -> bool {
    sockets.iter().any(|(_, socket)| match socket {
        Socket::Tcp(socket) if connections => {
            socket.local_endpoint().is_some_and(|local| local.port == port) || socket.listen_endpoint().port == port
        }
        Socket::Udp(socket) if datagrams => socket.endpoint().port == port,
        _ => false,
    })
}

/// The port that a socket of the stack has here, or zero.
fn local_port_of(sockets: &SocketSet<'static>, handle: SocketHandle) -> u16 {
    sockets.iter().find(|(known, _)| *known == handle).map_or(0, |(_, socket)| match socket {
        Socket::Tcp(socket) => socket.local_endpoint().map_or(0, |local| local.port),
        Socket::Udp(socket) => socket.endpoint().port,
        _ => 0,
    })
}

/// Fails if there are as many sockets as there can be.
fn room_for_one_more(sockets: &SocketSet<'static>) -> Result<(), Error> {
    if sockets.iter().count() < MOST_SOCKETS { Ok(()) } else { Err(Error::TooManySockets) }
}

impl Table {
    pub(super) fn new() -> Self {
        Self {
            entries: Vec::new(),
            pings: Vec::new(),
            leaving: Vec::new(),
            next_id: 1,
            // Not the same ports after every start: the other side may
            // remember a connection from before.
            next_port: FIRST_PORT + random::below((u16::MAX - FIRST_PORT) as u64) as u16,
            next_ident: random::u64() as u16,
            next_line: 1,
            seen: 0,
        }
    }

    /// A port nobody has. The stack does not know of one at which a program waits while it is open to nobody.
    pub(super) fn take_port(&mut self, sockets: &SocketSet<'static>) -> u16 {
        for _ in FIRST_PORT..u16::MAX {
            let port = self.next_port;
            self.next_port = if port == u16::MAX { FIRST_PORT } else { port + 1 };
            if !port_taken(sockets, port, true, true) && !self.entries.iter().any(|entry| entry.port == port) {
                return port;
            }
        }
        FIRST_PORT
    }

    /// A line that leads nowhere yet.
    fn new_line(&mut self) -> Line {
        self.next_line += 1;
        Line::new(self.next_line - 1)
    }

    fn entry(&mut self, program: u32, id: u32) -> Result<&mut Entry, Error> {
        let place = self.place(program, id)?;
        Ok(&mut self.entries[place])
    }

    /// Where the socket of a program is in the table. The number comes from the
    /// program, and what it leads to can be somebody else's.
    fn place(&self, program: u32, id: u32) -> Result<usize, Error> {
        let found = self.entries.iter().position(|entry| entry.id == id && entry.program == program);
        let place = found.ok_or(Error::NoSuchSocket)?;
        cpu::speculation_barrier();
        Ok(place)
    }

    /// The ports that the programs have, and those of what they have closed and is not over yet, for the judge of the
    /// frames.
    fn ports<'a>(&'a self, sockets: &'a SocketSet<'static>) -> impl Iterator<Item = Port> + 'a {
        let open = self.entries.iter().map(|entry| Port {
            protocol: entry.kind.protocol(),
            number: entry.local_port(sockets),
            owner: entry.owner(),
            open: entry.door.map(|door| door.open),
            hears_both: entry.is_both,
        });
        let leaving = self.leaving.iter().map(|leaving| Port {
            protocol: if matches!(leaving.how, Left::Draining { .. }) { Protocol::Udp } else { Protocol::Tcp },
            number: local_port_of(sockets, leaving.handle),
            owner: leaving.owner,
            open: None,
            hears_both: false,
        });
        open.chain(leaving).filter(|port| port.number != 0)
    }

    /// Fails if this socket cannot wait for others at that port, because another one does, or because a connection of
    /// another program has it. That one's answers would be taken for those of this one.
    fn is_free_for(&self, sockets: &SocketSet<'static>, entry: &Entry, port: u16) -> Result<(), Error> {
        let waits = |other: &Entry| other.id != entry.id && other.kind == Kind::Tcp && other.listening && other.port == port;
        let is_of_another = |other: Port| other.protocol == Protocol::Tcp && other.number == port && other.owner != entry.owner();
        if self.entries.iter().any(waits) || self.ports(sockets).any(is_of_another) { Err(Error::PortInUse) } else { Ok(()) }
    }

    /// Cuts every connection, of the programs and of those that were
    /// ending, that this computer has with an address of its own of which `is_gone` says so: the cable is out, or that
    /// address is gone. The sockets stay
    /// with their programs, which are told when they next use them.
    /// Returns how many connections of programs there were.
    pub(super) fn abort_connections(&mut self, sockets: &mut SocketSet<'static>, is_gone: impl Fn(IpAddress) -> bool) -> usize {
        let mut cut = 0;
        let mut ends = |handle| {
            let socket = sockets.get_mut::<tcp::Socket>(handle);
            let ends = socket.is_active() && socket.local_endpoint().is_some_and(|own| is_gone(address_of(own.addr)));
            if ends {
                socket.abort();
            }
            ends
        };
        for entry in self.entries.iter().filter(|entry| entry.kind == Kind::Tcp) {
            cut += usize::from(ends(entry.handle));
        }
        for leaving in &mut self.leaving {
            if matches!(leaving.how, Left::Closing { .. }) && ends(leaving.handle) {
                leaving.how = Left::Cut { looks: 0 };
            }
        }
        cut
    }

    /// Cuts everything, for the shutdown. Returns how many sockets the
    /// programs had.
    pub(super) fn abort_all(&mut self, sockets: &mut SocketSet<'static>) -> usize {
        self.abort_connections(sockets, |_| true);
        let open = self.entries.len();
        self.entries.clear();
        self.pings.clear();
        self.leaving.clear();
        open
    }
}

impl Net {
    /// Whether anything can be sent by somebody who knows addresses of four bytes, or of both kinds.
    fn connected(&self, is_both: bool) -> bool {
        self.link.up && (self.lease.is_some() || is_both && self.has_six())
    }

    /// Whether there is a way there: the computer has an address of that kind, and what is not on its own cable gets to a
    /// router. Without a router for addresses of four bytes it is tried, as it has always been.
    fn leads_to(&self, address: IpAddress) -> bool {
        match address {
            IpAddress::V4(_) => self.connected(false),
            IpAddress::V6(address) => self.link.up && self.subnets().lead_to(address, self.six_leads_out().0),
        }
    }

    /// Whether an echo request to this address is one to the computer itself: the system says so, and nobody else is asked.
    fn answers_itself(&self, address: IpAddress) -> bool {
        let is_loopback = match address {
            IpAddress::V4(address) => address.is_loopback(),
            IpAddress::V6(address) => address.is_loopback(),
        };
        is_loopback || self.is_own(address)
    }

    /// Whether the computer has this address itself.
    fn is_own(&self, address: IpAddress) -> bool {
        self.iface.ip_addrs().iter().any(|own| address_of(own.address()) == address)
    }

    /// Whether something about the sockets of the programs that somebody could wait for is not as it
    /// was at the last look. The stack says of what it has done itself that something has changed, but
    /// not all: a connection can be cut from here, or be given up while nothing can be sent. And who
    /// waits for room for a datagram has not to wait any more when the cable is pulled out.
    pub(super) fn sockets_changed(&mut self) -> bool {
        let can_send = u64::from(self.connected(false)) << 1 | u64::from(self.connected(true));
        let now = self.table.entries.iter().fold(can_send, |sum, entry| {
            let (state, reads, writes) = match entry.kind {
                Kind::Tcp => {
                    let socket = self.sockets.get::<tcp::Socket>(entry.handle);
                    (socket.state() as u64, socket.can_recv(), socket.can_send())
                }
                Kind::Udp => {
                    let socket = self.sockets.get::<udp::Socket>(entry.handle);
                    (0, socket.can_recv(), takes_a_datagram(socket))
                }
            };
            let one = u64::from(entry.id) << 8 | state << 2 | u64::from(reads) << 1 | u64::from(writes);
            // An odd number: what differs before the multiplication differs behind it.
            (sum.rotate_left(5) ^ one).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        });
        core::mem::replace(&mut self.table.seen, now) != now
    }

    /// Lets go of the sockets that have said what they had to say.
    pub(super) fn table_upkeep(&mut self, now_ms: u64) {
        let sockets = &mut self.sockets;
        self.table.leaving.retain_mut(|leaving| {
            let gone = match &mut leaving.how {
                Left::Closing { until_ms } => {
                    let socket = sockets.get_mut::<tcp::Socket>(leaving.handle);
                    if socket.state() == tcp::State::Closed {
                        true
                    } else {
                        if now_ms >= *until_ms {
                            socket.abort();
                            leaving.how = Left::Cut { looks: 0 };
                        }
                        false
                    }
                }
                Left::Draining { until_ms } => {
                    sockets.get::<udp::Socket>(leaving.handle).send_queue() == 0 || now_ms >= *until_ms
                }
                Left::Cut { looks } => {
                    *looks += 1;
                    *looks > 2
                }
            };
            if gone {
                sockets.remove(leaving.handle);
            }
            !gone
        });
        // The datagrams of a socket leave it one after the other, and one to a machine that is not there would hold up all
        // others for good. Anybody can bring that about who sends something under a false address to a program that answers.
        for entry in self.table.entries.iter_mut().filter(|entry| entry.kind == Kind::Udp) {
            let socket = sockets.get_mut::<udp::Socket>(entry.handle);
            let waiting = socket.send_queue() as u64;
            let gone = entry.line.sent.saturating_sub(waiting);
            if waiting == 0 && socket.can_send() || gone != entry.gone.0 {
                entry.gone = (gone, now_ms);
            } else if now_ms >= entry.gone.1 + UDP_PATIENCE_MS {
                // The stack gives up all of them, or none. What has come and was not read is lost as well.
                let own = socket.endpoint();
                socket.close();
                let _ = socket.bind(own);
                entry.gone = (entry.line.sent, now_ms);
            }
        }
    }

    /// Gives a socket for connections a fresh start: what it was connected
    /// to is ended in good order, by itself.
    fn fresh_connection(&mut self, program: u32, id: u32) -> Result<(), Error> {
        let entry = self.table.entry(program, id)?;
        if entry.kind != Kind::Tcp {
            return Err(Error::BadArgument);
        }
        if self.sockets.get::<tcp::Socket>(entry.handle).state() != tcp::State::Closed {
            room_for_one_more(&self.sockets)?;
            let fresh = tcp_socket()?;
            self.sockets.get_mut::<tcp::Socket>(entry.handle).close();
            let (owner, judged) = (entry.owner(), entry.judged());
            let old = core::mem::replace(&mut entry.handle, self.sockets.add(fresh));
            self.table.leaving.push(Leaving {
                handle: old,
                how: Left::Closing {
                    until_ms: millis() + TCP_LEAVE_MS,
                },
                owner,
                judged,
            });
        }
        let line = self.table.new_line();
        let entry = self.table.entry(program, id)?;
        self.sockets.get_mut::<tcp::Socket>(entry.handle).set_timeout(Some(TCP_SILENCE));
        (entry.listening, entry.port, entry.door, entry.is_connecting) = (false, 0, None, false);
        entry.line = line;
        Ok(())
    }

    /// Ends what this socket has open, and does not have it wait for anybody any more. It stays with its program, which is
    /// told `why`.
    fn end(&mut self, place: usize, why: Error) {
        let entry = &mut self.table.entries[place];
        match entry.kind {
            Kind::Tcp => self.sockets.get_mut::<tcp::Socket>(entry.handle).abort(),
            Kind::Udp => {
                // What waits in it goes nowhere any more, and nothing comes in.
                self.sockets.get_mut::<udp::Socket>(entry.handle).close();
                entry.line.to = None;
            }
        }
        (entry.listening, entry.port, entry.door) = (false, 0, None);
        entry.line.ended = Some(why);
    }
}

/// Tries `attempt` until it has a result, `timeout_ms` at the longest.
/// `stop` says when the caller is being ended.
fn wait_for<T>(
    timeout_ms: u64,
    stop: &dyn Fn() -> bool,
    mut attempt: impl FnMut(&mut Net) -> Result<Option<T>, Error>,
) -> Result<T, Error> {
    let end = millis().saturating_add(timeout_ms);
    let result = loop {
        WAITERS.enter();
        match with(&mut attempt) {
            None => break Err(Error::NoNetwork),
            Some(Err(error)) => break Err(error),
            Some(Ok(Some(value))) => {
                kick_soon();
                break Ok(value);
            }
            Some(Ok(None)) => {}
        }
        if stop() {
            break Err(Error::Interrupted);
        }
        let now = millis();
        if now >= end {
            break Err(Error::TimedOut);
        }
        task::wait_timeout(STEP_MS.min(end - now).max(1));
    };
    WAITERS.leave();
    result
}

/// Opens a socket for a program. Answers its number. `way` is who has to be allowed to go where it will lead.
pub fn open(program: u32, name: &str, kind: u64, way: Arc<Way>) -> Result<u32, Error> {
    with(|net| {
        let own = net.table.entries.iter().filter(|entry| entry.program == program).count();
        if own >= abi::MAX_SOCKETS || net.table.entries.len() >= MAX_ALL {
            return Err(Error::TooManySockets);
        }
        room_for_one_more(&net.sockets)?;
        let is_both = kind & abi::BOTH != 0;
        let (kind, handle) = match kind & !abi::BOTH {
            abi::TCP => (Kind::Tcp, net.sockets.add(tcp_socket()?)),
            abi::UDP => (Kind::Udp, net.sockets.add(udp_socket(UDP_PACKETS, [UDP_RECEIVE_BYTES, UDP_SEND_BYTES])?)),
            _ => return Err(Error::BadArgument),
        };
        let id = net.table.next_id;
        net.table.next_id = net.table.next_id.wrapping_add(1).max(1);
        let (name, name_len) = name_of(name);
        let line = net.table.new_line();
        net.table.entries.push(Entry {
            id,
            program,
            name,
            name_len,
            kind,
            is_both,
            handle,
            port: 0,
            listening: false,
            door: None,
            heard: Heard::default(),
            gone: (0, millis()),
            was_connected: false,
            is_connecting: false,
            way,
            line,
        });
        Ok(id)
    })
    .ok_or(Error::NoNetwork)?
}

/// Fails if this socket is one to which somebody can come who has an address of sixteen bytes, and the program has asked with a
/// call that could not say who that was.
pub fn is_for_four_only(program: u32, id: u32) -> Result<(), Error> {
    with(|net| if net.table.entry(program, id)?.is_both { Err(Error::BadArgument) } else { Ok(()) }).ok_or(Error::NoNetwork)?
}

/// Fails if a program cannot have datagrams come to this port with this socket at all, whoever may send them.
/// The user is not asked about that then.
pub fn can_bind(program: u32, id: u32, port: u16) -> Result<(), Error> {
    with(|net| {
        let entry = net.table.entry(program, id)?;
        if entry.kind != Kind::Udp || entry.port != 0 {
            return Err(Error::BadArgument);
        }
        if port != 0 && port_taken(&net.sockets, port, false, true) { Err(Error::PortInUse) } else { Ok(()) }
    })
    .ok_or(Error::NoNetwork)?
}

/// Gives a datagram socket a port to receive on; zero for any free one.
/// Answers the port. `door` says for whom it is open; only answers come in where there is none.
pub fn bind(program: u32, id: u32, port: u16, door: Option<Door>) -> Result<u16, Error> {
    can_bind(program, id, port)?;
    let port = with(|net| {
        let port = match port {
            0 => net.table.take_port(&net.sockets),
            // Somebody else can have taken it since.
            port if port_taken(&net.sockets, port, false, true) => return Err(Error::PortInUse),
            port => port,
        };
        let entry = net.table.entry(program, id)?;
        net.sockets
            .get_mut::<udp::Socket>(entry.handle)
            .bind(port)
            .map_err(|_| Error::BadArgument)?;
        (entry.port, entry.door) = (port, door);
        entry.heard.forget();
        // The program begins anew with it.
        entry.line.ended = None;
        Ok(port)
    })
    .ok_or(Error::NoNetwork)??;
    look_again_since(door);
    Ok(port)
}

/// Whoever has judged all doors since this one was judged has not seen it.
fn look_again_since(door: Option<Door>) {
    if door.is_some_and(|door| door.change != firewall::changes()) {
        firewall::look_again();
    }
}

/// Fails if a program cannot connect with this socket at all, wherever to. The user is not asked about that then.
pub fn can_connect(program: u32, id: u32) -> Result<(), Error> {
    with(|net| if net.table.entry(program, id)?.kind == Kind::Tcp { Ok(()) } else { Err(Error::BadArgument) })
        .ok_or(Error::NoNetwork)?
}

/// Whether the socket is being connected to that place already, for a program that comes back to wait for it.
pub fn is_connecting(program: u32, id: u32, to: End) -> bool {
    with(|net| net.table.entry(program, id).is_ok_and(|entry| entry.is_connecting && entry.line.to == Some(to))).unwrap_or(false)
}

/// Begins to connect a socket to a port of a machine. The program may go there: `pass` says so. [`stands`] waits
/// until the connection stands.
pub fn connect(program: u32, id: u32, (address, port): End, pass: Pass) -> Result<(), Error> {
    let change = pass.change;
    with(|net| {
        if port == 0 || !address.is_host() {
            return Err(Error::BadArgument);
        }
        if !net.leads_to(address) {
            return Err(Error::NoNetwork);
        }
        net.fresh_connection(program, id)?;
        let local = net.table.take_port(&net.sockets);
        let entry = net.table.entry(program, id)?;
        net.sockets
            .get_mut::<tcp::Socket>(entry.handle)
            .connect(net.iface.context(), (to_wire(address), port), local)
            .map_err(|_| Error::BadArgument)?;
        entry.was_connected = true;
        entry.line.passes((address, port), pass);
        Ok(())
    })
    .ok_or(Error::NoNetwork)??;
    if firewall::changes() != change {
        // Whoever has judged everything that was open then has not seen this one.
        firewall::look_again();
    }
    kick();
    Ok(())
}

/// Waits until the connection stands that [`connect`] has begun, and says whether it does. If the time is over it is not
/// made any more, or, with `goes_on`, it is all the same, for whoever comes back and waits again.
pub fn stands(program: u32, id: u32, timeout_ms: u64, goes_on: bool, stop: &dyn Fn() -> bool) -> Result<bool, Error> {
    let result = wait_for(timeout_ms.min(MAX_CONNECT_MS), stop, |net| {
        let entry = net.table.entry(program, id)?;
        let socket = net.sockets.get_mut::<tcp::Socket>(entry.handle);
        match socket.state() {
            tcp::State::SynSent | tcp::State::SynReceived => Ok(None),
            // Somebody here has ended it, the other side said no, or the cable went out.
            tcp::State::Closed | tcp::State::Listen => {
                // The stack has given it up by itself.
                let was_silent = millis().saturating_sub(entry.line.since_ms) >= TCP_SILENCE.total_millis();
                Ok(Some(Err(entry.line.ended.unwrap_or(match net.link.up {
                    true if was_silent => Error::TimedOut,
                    true => Error::Refused,
                    false => Error::NoNetwork,
                }))))
            }
            _ => {
                socket.set_timeout(Some(TCP_PATIENCE));
                Ok(Some(Ok(true)))
            }
        }
    });
    let is_open = matches!(result, Err(Error::TimedOut | Error::Interrupted));
    with(|net| {
        if let Ok(entry) = net.table.entry(program, id) {
            entry.is_connecting = is_open && goes_on;
            if is_open && !goes_on {
                // It is not to stand later, when nobody waits for it any more.
                net.sockets.get_mut::<tcp::Socket>(entry.handle).abort();
            }
        }
    });
    if is_open && !goes_on {
        kick();
    }
    match result {
        Err(Error::TimedOut) if goes_on => Ok(false),
        result => result?,
    }
}

/// Fails if a program cannot wait at this port with this socket at all, whoever may come. The user is not asked about
/// that then.
pub fn can_listen(program: u32, id: u32, port: u16) -> Result<(), Error> {
    with(|net| net.can_listen(program, id, port)).ok_or(Error::NoNetwork)?
}

/// Makes a socket wait on a port for a machine to connect. `door` says who may. If that is nobody the program waits all
/// the same.
pub fn listen(program: u32, id: u32, port: u16, door: Door) -> Result<(), Error> {
    with(|net| {
        // Somebody else can have taken the port since the user was asked.
        net.can_listen(program, id, port)?;
        let entry = net.table.entry(program, id)?;
        // One that waits there already goes on to: somebody may be about to connect.
        if !(entry.listening && entry.port == port) {
            net.fresh_connection(program, id)?;
            let entry = net.table.entry(program, id)?;
            (entry.port, entry.listening) = (port, true);
        }
        let place = net.table.place(program, id)?;
        net.open_door(place, door);
        Ok(())
    })
    .ok_or(Error::NoNetwork)??;
    look_again_since(Some(door));
    Ok(())
}

/// The machine that has connected to a socket that listens, if one has that may come. `here` is where the computer is.
fn who_has_come(entry: &Entry, socket: &mut tcp::Socket<'static>, here: &Whereabouts) -> Option<End> {
    let (port, open) = (entry.port, entry.open());
    let remote = socket.remote_endpoint().map(end_of);
    let may_stay = remote.is_some_and(|(address, _)| (entry.is_both || !is_six(address)) && here.lets_in(open, address));
    match socket.state() {
        // The stack does not know of the program.
        tcp::State::Closed if open == Open::default() => None,
        tcp::State::Listen if open != Open::default() => None,
        tcp::State::SynReceived if may_stay => None,
        tcp::State::Closed | tcp::State::Listen | tcp::State::SynReceived => {
            // Somebody came and was gone before anybody looked: the
            // socket waits for the next one, if one may come.
            listen_anew(socket, port, open);
            None
        }
        _ if !may_stay => {
            listen_anew(socket, port, open);
            None
        }
        _ => remote,
    }
}

/// Lets go of whoever is connected, and has the stack listen again, if anybody may come.
fn listen_anew(socket: &mut tcp::Socket<'static>, port: u16, open: Open) {
    socket.abort();
    if open != Open::default() {
        let _ = socket.listen(port);
    }
}

/// Waits until a machine has connected to a listening socket. Answers its
/// address and port.
pub fn accept(program: u32, id: u32, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<End, Error> {
    let (remote, door) = wait_for(timeout_ms, stop, |net| {
        let entry = net.table.entry(program, id)?;
        if entry.kind != Kind::Tcp || !entry.listening {
            return Err(entry.line.ended.unwrap_or(Error::BadArgument));
        }
        let socket = net.sockets.get_mut::<tcp::Socket>(entry.handle);
        let Some(remote) = who_has_come(entry, socket, &net.whereabouts) else {
            return Ok(None);
        };
        socket.set_timeout(Some(TCP_PATIENCE));
        let line = net.table.new_line();
        let entry = net.table.entry(program, id)?;
        entry.listening = false;
        entry.was_connected = true;
        entry.line = Line { to: Some(remote), has_come_in: true, ..line };
        Ok(Some((remote, entry.door.take())))
    })?;
    // While the doors are judged again nobody knows of this connection: it has just got a line of its own.
    look_again_since(door);
    Ok(remote)
}

/// Those who are woken when something may have happened to a socket.
pub fn waiting() -> &'static WaitList {
    &WAITERS
}

/// What of [`poll`] is so for a socket of a program that waits for several things. Whoever would
/// be told of an error has not to wait for that either.
pub fn found(program: u32, id: u32, wanted: u32) -> u32 {
    let found = with(|net| {
        let connected = [false, true].map(|is_both| net.connected(is_both));
        let entry = net.table.entry(program, id).ok()?;
        let (reads, writes, is_over) = match entry.kind {
            // Whoever sends before a machine has come is told that nobody is there.
            Kind::Tcp if entry.listening && wanted & poll::WRITE != 0 => return None,
            Kind::Tcp if entry.listening => {
                let socket = net.sockets.get_mut::<tcp::Socket>(entry.handle);
                (who_has_come(entry, socket, &net.whereabouts).is_some(), false, false)
            }
            Kind::Tcp => {
                let socket = net.sockets.get::<tcp::Socket>(entry.handle);
                match socket.state() {
                    tcp::State::SynSent | tcp::State::SynReceived => (false, false, false),
                    _ if !entry.was_connected => return None,
                    _ => {
                        // Once the other side has nothing more to say, whoever reads is at the end. It
                        // may still wait for an answer: it is over only when nothing can be sent either.
                        let is_over = !socket.may_send();
                        (socket.can_recv() || !socket.may_recv(), socket.can_send() || is_over, is_over)
                    }
                }
            }
            // Without a port nothing can come.
            Kind::Udp if entry.port == 0 && wanted & poll::READ != 0 => return None,
            Kind::Udp => {
                let socket = net.sockets.get::<udp::Socket>(entry.handle);
                (socket.can_recv(), takes_a_datagram(socket) || !connected[usize::from(entry.is_both)], false)
            }
        };
        let bit = |is_so: bool, bit: u32| if is_so { bit } else { 0 };
        Some(bit(reads, poll::READ) | bit(writes, poll::WRITE) | bit(is_over, poll::ENDED))
    });
    match found.flatten() {
        Some(found) if wanted & poll::ASKED == 0 => found,
        _ => poll::FAILED,
    }
}

/// Whether a program can send `length` bytes there without anybody being asked: it is a connection, or an answer to
/// somebody who was let in, or a socket that has sent something there before, and no rule has changed since. An error if it could not even if it was allowed to.
pub fn is_passed(program: u32, id: u32, (address, port): End, length: usize) -> Result<bool, Error> {
    with(|net| {
        let entry = net.table.entry(program, id)?;
        if entry.kind == Kind::Tcp || length == 0 {
            return Ok(true);
        }
        // Whoever answers there could not be named to a program that does not know such addresses.
        if length > most_bytes_to(address) || port == 0 || !takes_datagrams(address) || is_six(address) && !entry.is_both {
            return Err(Error::BadArgument);
        }
        if entry.heard.has_heard((address, port)).is_some() && net.whereabouts.lets_in(entry.open(), address) {
            return Ok(true);
        }
        Ok(entry.line.to == Some((address, port)) && entry.line.change == firewall::changes() && entry.line.ended.is_none())
    })
    .ok_or(Error::NoNetwork)?
}

/// A socket for datagrams may send there.
pub fn passes(program: u32, id: u32, to: End, pass: Pass) -> Result<(), Error> {
    with(|net| net.table.entry(program, id).map(|entry| entry.line.passes(to, pass))).ok_or(Error::NoNetwork)?
}

/// Sends. A connection takes as many of the bytes as it has room for, at
/// least one, and answers how many. A datagram socket sends all of them as
/// one datagram to `to`.
pub fn send(
    program: u32,
    id: u32,
    bytes: &[u8],
    timeout_ms: u64,
    to: Option<End>,
    stop: &dyn Fn() -> bool,
) -> Result<usize, Error> {
    if bytes.is_empty() {
        return Ok(0);
    }
    wait_for(timeout_ms, stop, |net| {
        let is_there_a_way = to.is_some_and(|(address, _)| net.leads_to(address));
        let entry = net.table.entry(program, id)?;
        if let Some(why) = entry.line.ended {
            return Err(why);
        }
        match entry.kind {
            Kind::Tcp => {
                let socket = net.sockets.get_mut::<tcp::Socket>(entry.handle);
                if !socket.may_send() {
                    return Err(match (socket.state(), entry.was_connected) {
                        (tcp::State::SynSent | tcp::State::SynReceived, _) => return Ok(None),
                        (_, true) => Error::ConnectionClosed,
                        (_, false) => Error::NotConnected,
                    });
                }
                match socket.send_slice(bytes) {
                    Ok(0) => Ok(None),
                    Ok(taken) => {
                        entry.line.sent += taken as u64;
                        Ok(Some(taken))
                    }
                    Err(_) => Err(Error::ConnectionClosed),
                }
            }
            Kind::Udp => {
                let Some((address, port)) = to else {
                    return Err(Error::BadArgument);
                };
                if bytes.len() > most_bytes_to(address) || port == 0 || !takes_datagrams(address) {
                    return Err(Error::BadArgument);
                }
                if !is_there_a_way {
                    return Err(Error::NoNetwork);
                }
                if entry.port == 0 {
                    // It sends before it was given a port: it gets one.
                    let own = net.table.take_port(&net.sockets);
                    let entry = net.table.entry(program, id)?;
                    net.sockets
                        .get_mut::<udp::Socket>(entry.handle)
                        .bind(own)
                        .map_err(|_| Error::BadArgument)?;
                    entry.port = own;
                }
                // An answer comes from the address that was written to, if the computer still has it.
                let from = net.table.entry(program, id)?.heard.has_heard((address, port)).filter(|own| net.is_own(*own));
                let entry = net.table.entry(program, id)?;
                let to = udp::UdpMetadata { local_address: from.map(to_wire), ..(to_wire(address), port).into() };
                match net.sockets.get_mut::<udp::Socket>(entry.handle).send_slice(bytes, to) {
                    Ok(()) => {
                        entry.line.sent += bytes.len() as u64;
                        Ok(Some(bytes.len()))
                    }
                    Err(udp::SendError::BufferFull) => Ok(None),
                    Err(udp::SendError::Unaddressable) => Err(Error::BadArgument),
                }
            }
        }
    })
}

/// Receives into `buffer`. A connection answers how many bytes it wrote;
/// zero says the other side has ended it and everything was read. A
/// datagram socket writes one datagram, cut if the buffer is too small,
/// and says where it came from.
pub fn receive(
    program: u32,
    id: u32,
    buffer: &mut [u8],
    timeout_ms: u64,
    stop: &dyn Fn() -> bool,
) -> Result<(usize, Option<End>), Error> {
    wait_for(timeout_ms, stop, |net| {
        let entry = net.table.entry(program, id)?;
        if let Some(why) = entry.line.ended {
            return Err(why);
        }
        match entry.kind {
            Kind::Tcp => {
                let socket = net.sockets.get_mut::<tcp::Socket>(entry.handle);
                if matches!(socket.state(), tcp::State::SynSent | tcp::State::SynReceived) {
                    return Ok(None);
                }
                if buffer.is_empty() {
                    return Ok(Some((0, None)));
                }
                match socket.recv_slice(buffer) {
                    Ok(0) => Ok(None),
                    Ok(taken) => {
                        entry.line.received += taken as u64;
                        Ok(Some((taken, None)))
                    }
                    Err(tcp::RecvError::Finished) => Ok(Some((0, None))),
                    Err(tcp::RecvError::InvalidState) if entry.was_connected => Err(Error::ConnectionClosed),
                    Err(tcp::RecvError::InvalidState) => Err(Error::NotConnected),
                }
            }
            Kind::Udp => {
                if entry.port == 0 {
                    // No port: nothing can come.
                    return Err(Error::NotConnected);
                }
                match net.sockets.get_mut::<udp::Socket>(entry.handle).recv() {
                    Ok((datagram, about)) => {
                        let from = end_of(about.endpoint);
                        if is_six(from.0) && !entry.is_both {
                            return Ok(None);
                        }
                        let taken = datagram.len().min(buffer.len());
                        buffer[..taken].copy_from_slice(&datagram[..taken]);
                        entry.line.received += taken as u64;
                        if let Some(own) = about.local_address {
                            entry.heard.hears(from, address_of(own));
                        }
                        Ok(Some((taken, Some(from))))
                    }
                    Err(_) => Ok(None),
                }
            }
        }
    })
}

/// Waits until the other side of a connection has said that it has everything
/// that was sent.
pub fn flush(program: u32, id: u32, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<(), Error> {
    wait_for(timeout_ms, stop, |net| {
        let entry = net.table.entry(program, id)?;
        if entry.kind != Kind::Tcp {
            return Err(Error::BadArgument);
        }
        if !entry.was_connected {
            return Err(Error::NotConnected);
        }
        if let Some(why) = entry.line.ended {
            return Err(why);
        }
        let socket = net.sockets.get_mut::<tcp::Socket>(entry.handle);
        match socket.send_queue() {
            // However the connection has ended since.
            0 => Ok(Some(())),
            _ if socket.state() == tcp::State::Closed => Err(Error::ConnectionClosed),
            _ => Ok(None),
        }
    })
}

/// Closes a socket. A connection is ended in good order; what was sent
/// before still goes out.
pub fn close(program: u32, id: u32) -> Result<(), Error> {
    with(|net| {
        let place = net.table.place(program, id)?;
        let entry = net.table.entries.remove(place);
        let now = millis();
        let how = match entry.kind {
            Kind::Tcp => {
                net.sockets.get_mut::<tcp::Socket>(entry.handle).close();
                Left::Closing {
                    until_ms: now + TCP_LEAVE_MS,
                }
            }
            Kind::Udp => Left::Draining {
                until_ms: now + UDP_LEAVE_MS,
            },
        };
        net.table.leaving.push(Leaving {
            handle: entry.handle,
            how,
            owner: entry.owner(),
            judged: entry.judged(),
        });
        Ok(())
    })
    .ok_or(Error::NoSuchSocket)??;
    kick();
    Ok(())
}

/// Takes everything a program had open: it has ended. Its connections are
/// cut. Returns how many sockets it had.
pub fn close_all(program: u32) -> usize {
    let closed = with(|net| {
        net.forget_names(program);
        let mut closed = 0;
        let table = &mut net.table;
        let sockets = &mut net.sockets;
        let leaving = &mut table.leaving;
        table.entries.retain(|entry| {
            if entry.program != program {
                return true;
            }
            closed += 1;
            match entry.kind {
                Kind::Tcp => {
                    sockets.get_mut::<tcp::Socket>(entry.handle).abort();
                    leaving.push(Leaving {
                        handle: entry.handle,
                        how: Left::Cut { looks: 0 },
                        owner: entry.owner(),
                        judged: None,
                    });
                }
                Kind::Udp => {
                    sockets.remove(entry.handle);
                }
            }
            false
        });
        table.pings.retain(|ping| {
            if ping.program == program {
                sockets.remove(ping.handle);
            }
            ping.program != program
        });
        closed
    })
    .unwrap_or(0);
    if closed > 0 {
        kick();
    }
    closed
}

/// An answer to an echo request.
#[derive(Clone, Copy)]
pub struct Pong {
    pub from: IpAddress,
    /// How long it took, in microseconds.
    pub micros: u32,
    /// How many more routers the answer could have passed.
    pub ttl: u8,
    /// How many of the request's bytes came back.
    pub bytes: u32,
}

/// Whether nothing goes over the cable for an echo request to this address.
pub fn answers_itself(address: IpAddress) -> bool {
    with(|net| net.answers_itself(address)).unwrap_or(false)
}

/// Sends one echo request to an address and waits for the answer. `number`
/// tells the requests of one series apart. Whoever has found that the address
/// `is_own` has asked nobody whether anything may go out.
pub fn ping(
    program: u32,
    name: &str,
    address: IpAddress,
    is_own: bool,
    number: u16,
    timeout_ms: u64,
    stop: &dyn Fn() -> bool,
) -> Result<Pong, Error> {
    let asked = with(|net| {
        if !net.connected(true) {
            return Err(Error::NoNetwork);
        }
        if net.answers_itself(address) {
            // Nothing goes over the cable.
            return Ok(None);
        }
        if is_own {
            // The computer has lost it since.
            return Err(Error::NoNetwork);
        }
        if !address.is_host() {
            return Err(Error::BadArgument);
        }
        if !net.leads_to(address) {
            return Err(Error::NoNetwork);
        }
        room_for_one_more(&net.sockets)?;
        let ident = net.table.next_ident;
        net.table.next_ident = ident.wrapping_add(1);
        let buffer = || icmp::PacketBuffer::new(vec![icmp::PacketMetadata::EMPTY; 2], vec![0u8; 256]);
        let mut socket = icmp::Socket::new(buffer(), buffer());
        socket.bind(icmp::Endpoint::Ident(ident)).map_err(|_| Error::BadArgument)?;
        let mut bytes = [0; PING_HEADER + PING_DATA.len()];
        match address {
            IpAddress::V4(_) => {
                let request = Icmpv4Repr::EchoRequest { ident, seq_no: number, data: &PING_DATA };
                request.emit(&mut Icmpv4Packet::new_unchecked(&mut bytes[..]), &ChecksumCapabilities::default());
            }
            IpAddress::V6(to) => {
                let request = Icmpv6Repr::EchoRequest { ident, seq_no: number, data: &PING_DATA };
                // Its checksum is about the address that it comes from as well, and the stack finds that later.
                let (from, to) = (to_v6(Ipv6::UNSPECIFIED), to_v6(to));
                request.emit(&from, &to, &mut Icmpv6Packet::new_unchecked(&mut bytes[..]), &ChecksumCapabilities::ignored());
            }
        }
        socket.send_slice(&bytes, to_wire(address)).map_err(|_| Error::BadArgument)?;
        let handle = net.sockets.add(socket);
        let (name, name_len) = name_of(name);
        net.table.pings.push(Ping {
            program,
            name,
            name_len,
            handle,
            to: address,
        });
        Ok(Some((handle, ident, micros())))
    })
    .ok_or(Error::NoNetwork)??;
    let Some((handle, ident, sent_us)) = asked else {
        return Ok(Pong {
            from: address,
            micros: 0,
            ttl: OWN_TTL,
            bytes: abi::PING_BYTES as u32,
        });
    };
    kick();
    let result = wait_for(timeout_ms, stop, |net| {
        if !net.table.pings.iter().any(|ping| ping.handle == handle) {
            // The program was ended while it waited.
            return Err(Error::Interrupted);
        }
        // The answer is read where it passed, which is where its time to
        // live can be seen.
        Ok(net.port.seen.take_echo(ident, number).map(|echo| Pong {
            from: echo.from,
            micros: echo.at_us.saturating_sub(sent_us).min(u32::MAX as u64) as u32,
            ttl: echo.ttl,
            bytes: echo.bytes as u32,
        }))
    });
    with(|net| {
        if let Some(index) = net.table.pings.iter().position(|ping| ping.handle == handle) {
            net.table.pings.remove(index);
            net.sockets.remove(handle);
        }
    });
    result
}

/// The machines on the cable that the system has heard from, with addresses of both kinds.
pub fn all_neighbours() -> Vec<PeerRecord> {
    let of_now = |net: &mut Net| {
        let now = millis();
        let record = |neighbour: Neighbour| PeerRecord {
            remote: neighbour.address.to_mapped(),
            mac: neighbour.mac.0,
            age_seconds: (now.saturating_sub(neighbour.heard_ms) / 1000) as u32,
            ..PeerRecord::empty()
        };
        net.port.seen.neighbours().into_iter().map(record).collect()
    };
    with(of_now).unwrap_or_default()
}

/// Those of them that have an address of four bytes, for a program that knows no other.
pub fn neighbours() -> Vec<NeighbourRecord> {
    let record = |peer: PeerRecord| match IpAddress::from_mapped(peer.remote) {
        IpAddress::V4(address) => {
            Some(NeighbourRecord { address: address.0, mac: peer.mac, reserved: [0; 2], age_seconds: peer.age_seconds })
        }
        IpAddress::V6(_) => None,
    };
    all_neighbours().into_iter().filter_map(record).collect()
}

/// Something that leads somewhere, for whoever judges it again.
#[derive(Clone)]
pub(super) struct Judged {
    number: u64,
    /// The program it is of.
    program: u32,
    way: Arc<Way>,
    to: End,
    how: How,
    protocol: Protocol,
}

/// Why it is there.
#[derive(Clone)]
enum How {
    /// The program wanted it, and had these names for the place.
    Went(Arc<[Name]>),
    /// Somebody else has come to this port of the program.
    Came(u16),
}

/// A socket that waits for others, for whoever finds out for whom it is open now.
pub(super) struct Waits {
    /// The number of its line.
    number: u64,
    way: Arc<Way>,
    port: u16,
    protocol: Protocol,
}

impl Waits {
    /// For whom it is open as the rules are now. Not for whoever holds the lock on the network.
    pub fn is_open_to(&self) -> Open {
        self.way.is_open_to(self.port, self.protocol)
    }
}

impl Judged {
    /// Whether it may stay as the rules are now. Not for whoever holds the lock on the network.
    pub fn may_stay(&self) -> bool {
        let (address, port) = self.to;
        match &self.how {
            How::Went(names) => self.way.still_goes(address, port, self.protocol, names),
            How::Came(on) => {
                let open = self.way.is_open_to(*on, self.protocol);
                with(|net| net.whereabouts.lets_in(open, address)) == Some(true)
            }
        }
    }

    /// Writes into the log that it was ended. A UDP socket has no connection that could end: what it sends there from now
    /// on is refused.
    pub fn tell(&self) {
        if self.protocol == Protocol::Tcp {
            let name = self.way.own().program().name();
            log_info!("Ended a connection of {name} (program {}): the firewall does not allow it any more", self.program);
        }
    }
}

impl Net {
    /// Says to the judge of the frames which ports the programs have, if they are others than at the last look.
    pub(super) fn tell_ports(&mut self) {
        if self.port.firewall.has_ports(self.table.ports(&self.sockets)) {
            return;
        }
        // Without memory for the list the old one counts until the next look: what is new in it is open to nobody.
        if let Ok(ports) = room::gather(self.table.ports(&self.sockets)) {
            self.port.firewall.set_ports(ports);
        }
    }

    /// Those who were kept from coming to a program since the last time.
    pub(super) fn kept_out(&mut self, now_ms: u64) -> Vec<(Arc<Program>, Attempt, u32)> {
        self.knocks_told_ms = now_ms;
        let mut list = Vec::new();
        for (Knock { protocol, from, port, owner, .. }, times) in self.port.take_knocks() {
            // Its program may have ended since.
            let Some(entry) = self.table.entries.iter().find(|entry| entry.owner() == owner) else {
                continue;
            };
            let attempt = Attempt {
                host: None,
                address: Some(from),
                port,
                kind: if protocol == Protocol::Tcp { abi::TCP } else { abi::UDP } as u8,
                is_local: scope_of_guest(from, &self.whereabouts.own) == Scope::Local,
                has_come_in: true,
            };
            let _ = room::push(&mut list, (entry.way.own().program().clone(), attempt, times));
        }
        list
    }

    /// The sockets that wait for others.
    pub(super) fn doors(&self) -> Result<Vec<Waits>, NoMemory> {
        room::gather(self.table.entries.iter().filter(|entry| entry.door.is_some()).map(|entry| Waits {
            number: entry.line.number,
            way: entry.way.clone(),
            port: entry.port,
            protocol: entry.kind.protocol(),
        }))
    }

    /// This socket has this door from now on, if it still waits.
    pub(super) fn set_door(&mut self, waits: &Waits, door: Door) {
        let is_it = |entry: &Entry| entry.line.number == waits.number && entry.door.is_some();
        if let Some(place) = self.table.entries.iter().position(is_it) {
            self.open_door(place, door);
        }
    }

    /// Fails if a program cannot wait for others at this port with this socket.
    fn can_listen(&self, program: u32, id: u32, port: u16) -> Result<(), Error> {
        let entry = &self.table.entries[self.table.place(program, id)?];
        if entry.kind != Kind::Tcp || port == 0 {
            return Err(Error::BadArgument);
        }
        self.table.is_free_for(&self.sockets, entry, port)
    }

    /// Opens the door of this socket to these, and to nobody else: who is about to come in and may not is sent away.
    fn open_door(&mut self, place: usize, door: Door) {
        let entry = &mut self.table.entries[place];
        entry.door = Some(door);
        if entry.kind == Kind::Tcp {
            let socket = self.sockets.get_mut::<tcp::Socket>(entry.handle);
            let _ = who_has_come(entry, socket, &self.whereabouts);
        }
    }

    /// Everything that leads somewhere, also what programs have closed and is not over yet.
    pub(super) fn judged(&self) -> Result<Vec<Judged>, NoMemory> {
        // One that has nothing to say any more, and only remembers that it was there, is not.
        let is_open = |handle| self.sockets.get::<tcp::Socket>(handle).is_open();
        let open = self.table.entries.iter().filter(|entry| entry.kind == Kind::Udp || is_open(entry.handle));
        let leaving = self.table.leaving.iter().filter(|leaving| match leaving.how {
            Left::Closing { .. } => is_open(leaving.handle),
            Left::Draining { .. } => true,
            Left::Cut { .. } => false,
        });
        room::gather(open.filter_map(Entry::judged).chain(leaving.filter_map(|leaving| leaving.judged.clone())))
    }

    /// Ends this, because it is not allowed any more. Returns whether it was still there.
    pub(super) fn cut(&mut self, judged: &Judged) -> bool {
        // A socket for datagrams can lead somewhere else by now, where it was allowed to.
        let is_it = |entry: &Entry| entry.line.number == judged.number && entry.line.to == Some(judged.to);
        if let Some(place) = self.table.entries.iter().position(is_it) {
            self.end(place, Error::Blocked);
            return true;
        }
        let is_it = |leaving: &&mut Leaving| leaving.judged.as_ref().is_some_and(|left| left.number == judged.number);
        let Some(leaving) = self.table.leaving.iter_mut().find(is_it) else {
            return false;
        };
        leaving.judged = None;
        match leaving.how {
            Left::Closing { .. } => {
                self.sockets.get_mut::<tcp::Socket>(leaving.handle).abort();
                leaving.how = Left::Cut { looks: 0 };
            }
            // It has nothing to send any more, and goes at the next look.
            Left::Draining { .. } => self.sockets.get_mut::<udp::Socket>(leaving.handle).close(),
            Left::Cut { .. } => {}
        }
        true
    }
}

/// Ends the line with this number, also one that only waits for somebody. The program finds that its connection is
/// closed. Fails if there is none any more.
pub fn end(number: u64) -> Result<(), Error> {
    with(|net| {
        let place = net.table.entries.iter().position(|entry| entry.line.number == number).ok_or(Error::NotFound)?;
        net.end(place, Error::ConnectionClosed);
        Ok(())
    })
    .ok_or(Error::NotFound)??;
    kick();
    Ok(())
}

/// Hands `tell` every connection there is, and every socket that waits for something, each with the name of its program,
/// the name of the other end and the place of the rules.
pub fn connections(mut tell: impl FnMut(ConnectionRecord, [&str; 3]) -> Result<(), NoMemory>) -> Result<(), NoMemory> {
    with(|net| {
        let now = millis();
        for entry in &net.table.entries {
            let (state, local_port) = (entry.state(&net.sockets), entry.local_port(&net.sockets));
            if state == abi::state::IDLE {
                continue;
            }
            let line = &entry.line;
            let to = line.to;
            let scope_of = if line.has_come_in { scope_of_guest } else { scope_of };
            let is_local = to.is_some_and(|(address, _)| scope_of(address, &net.whereabouts.own) == Scope::Local);
            let door = entry.door.map_or(0, |Door { open, .. }| {
                WAITS | if open.local { OPEN_TO_LOCAL } else { 0 } | if open.internet { OPEN_TO_INTERNET } else { 0 }
            });
            let record = ConnectionRecord {
                number: line.number,
                sent: line.sent,
                received: line.received,
                program: entry.program,
                seconds: u32::try_from(now.saturating_sub(line.since_ms) / 1000).unwrap_or(u32::MAX),
                address: to.map_or([0; 16], |(address, _)| address.to_mapped()),
                port: to.map_or(0, |(_, port)| port),
                local_port,
                kind: if entry.kind == Kind::Tcp { abi::TCP as u8 } else { abi::UDP as u8 },
                state,
                flags: if line.has_come_in { CAME_IN } else { 0 } | if is_local { LOCAL } else { 0 } | door,
                ..ConnectionRecord::default()
            };
            let program = entry.way.own().program();
            let host = line.names.first().map(ToString::to_string).unwrap_or_default();
            tell(record, [program.name(), &host, program.place()])?;
        }
        Ok(())
    })
    .unwrap_or(Ok(()))
}

/// What a socket for connections is doing, as the calls say it.
fn state_of(socket: &tcp::Socket<'static>) -> u8 {
    match socket.state() {
        tcp::State::Closed => abi::state::IDLE,
        tcp::State::Listen => abi::state::LISTENING,
        tcp::State::SynSent | tcp::State::SynReceived => abi::state::CONNECTING,
        tcp::State::Established => abi::state::CONNECTED,
        _ => abi::state::CLOSING,
    }
}

/// Every socket and whose it is, with addresses of both kinds.
pub fn all() -> Vec<PeerRecord> {
    with(|net| {
        let four = IpAddress::V4(net.lease.as_ref().map(|lease| lease.address).unwrap_or_default());
        let mut records = Vec::new();
        for entry in &net.table.entries {
            let (own, remote) = match entry.kind {
                Kind::Tcp => {
                    let socket = net.sockets.get::<tcp::Socket>(entry.handle);
                    (socket.local_endpoint().map(end_of), socket.remote_endpoint().map(end_of))
                }
                Kind::Udp => (None, None),
            };
            // Without another end it has all addresses of the kinds that its program knows.
            let own = own.map_or(if entry.is_both { Ipv6::UNSPECIFIED.into() } else { four }, |(address, _)| address);
            records.push(PeerRecord {
                local: own.to_mapped(),
                remote: remote.map_or([0; 16], |(address, _)| address.to_mapped()),
                local_port: entry.local_port(&net.sockets),
                remote_port: remote.map_or(0, |(_, port)| port),
                program: entry.program,
                kind: if entry.kind == Kind::Tcp { abi::TCP } else { abi::UDP } as u8,
                state: entry.state(&net.sockets),
                name_len: entry.name_len,
                name: entry.name,
                ..PeerRecord::empty()
            });
        }
        for ping in &net.table.pings {
            records.push(PeerRecord {
                local: net.iface.get_source_address(&to_wire(ping.to)).map_or([0; 16], |own| address_of(own).to_mapped()),
                remote: ping.to.to_mapped(),
                program: ping.program,
                kind: abi::PING as u8,
                state: abi::state::CONNECTING,
                name_len: ping.name_len,
                name: ping.name,
                ..PeerRecord::empty()
            });
        }
        records
    })
    .unwrap_or_default()
}

/// The same for a program that knows addresses of four bytes only: an end with another one is none to it.
pub fn list() -> Vec<SocketRecord> {
    let four = |address| match IpAddress::from_mapped(address) {
        IpAddress::V4(address) => Some(address.0),
        IpAddress::V6(_) => None,
    };
    let own = super::info().address.unwrap_or_default();
    let record = |peer: PeerRecord| {
        let remote = four(peer.remote);
        SocketRecord {
            program: peer.program,
            local_port: peer.local_port,
            remote_port: remote.map_or(0, |_| peer.remote_port),
            local: four(peer.local).unwrap_or(own.0),
            remote: remote.unwrap_or_default(),
            kind: peer.kind,
            state: peer.state,
            name_len: peer.name_len,
            name: peer.name,
            ..SocketRecord::empty()
        }
    };
    all().into_iter().map(record).collect()
}
