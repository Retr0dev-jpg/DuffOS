//! The network: how it stands, names, echo requests, and sockets.
//!
//! ```ignore
//! use duffos_sdk::net::Tcp;
//!
//! let mut connection = Tcp::connect_by_name("example.org", 80, 10_000)?;
//! connection.send_all(b"GET / HTTP/1.0\r\nHost: example.org\r\n\r\n", 5000)?;
//! let mut page = [0u8; 2048];
//! let read = connection.receive(&mut page, 5000)?;
//! ```
//!
//! Everything that waits takes the longest it may wait, in milliseconds,
//! and fails with [`Error::TimedOut`] after that. A wait also ends, with
//! [`Error::Interrupted`], when the program is being ended, and in a
//! program with a window when the user presses Ctrl+C or closes the
//! window; the key or the request is still among the events then.
//!
//! What a program has open is closed when it ends, however it ends. A
//! [`Tcp`] or a [`Udp`] that goes out of scope is closed at once.
//!
//! Nothing here is encrypted: the
//! module `web` has HTTPS, for a program that asks for it. A datagram carries
//! [`MAX_DATAGRAM`] bytes at most, and [`MAX_DATAGRAM_SIX`] over IPv6. A listening socket takes one connection at a
//! time.
//!
//! # Two kinds of addresses
//!
//! The system speaks IPv4 and, where a router offers it, IPv6. A program that names the other computer needs to know
//! nothing of that: [`Tcp::connect_by_name`] tries the addresses that there are, those of sixteen bytes first if they lead
//! to the Internet from here. One that has to do with addresses itself has them as an [`IpAddress`], and the functions with
//! `any` in their name take and give those: [`Tcp::connect_any`], [`Udp::send_any`], [`Udp::receive_any`]. The others know
//! addresses of four bytes only.
//!
//! A program that waits for others is reached at the address of four bytes alone, unless it says that it knows both kinds:
//! [`Tcp::open_for_both`] with [`Tcp::accept_any`], and [`Udp::open_for_both`]. The firewall asks no other question then,
//! and holds for both.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_abi::{Address6, Endpoint, Endpoint6, Error, NetInfo, NetInfo6, PeerRecord, PingReply, call, net as abi, poll};
use duffos_lang::tr;
pub use duffos_abi::net::{MAX_ADDRESSES, MAX_ADDRESSES_OF_BOTH, MAX_DATAGRAM, MAX_DATAGRAM_SIX, MAX_SOCKETS, PING_BYTES};
pub use duffos_net::peers::{End, Neighbour, Pong, SocketInfo, SocketKind, SocketState};
pub use duffos_net::addr::{DEFAULT_COMPUTER_NAME, MAX_COMPUTER_NAME, Manual, ManualError, computer_name_of, mask_of};
pub use duffos_net::status::Clock;
pub use duffos_net::time::Zone;
/// Amounts of bytes and spans of time in words, as the system says them.
pub use duffos_net::words;
pub use duffos_net::status::{State6, Status6};
pub use duffos_net::{Counters, IpAddress, Ipv4, Ipv6, Link, Mac, Source, State, Status, Unused};
use duffos_net::tries::patience_ms;

use crate::poll::Awaited;
use crate::{sys, time};

// The words of `ping` name the bytes a request carries; the system sends
// that many.
const _: () = assert!(duffos_net::PING_BYTES == PING_BYTES);

/// How the network stands: the adapter, the cable, the address and who
/// gave it, what went over the cable. A system without an adapter answers
/// with [`State::NoAdapter`] and nothing else. It is [`State::Connected`] with an address of either kind: one that has only
/// those of sixteen bytes ([`status6`]) has no `address` here.
pub fn status() -> Status {
    let mut info = NetInfo::empty();
    // SAFETY: the kernel writes one `NetInfo` to the address, which is
    // that of a `NetInfo` of this function.
    let answer = unsafe { sys::ask(call::NET_INFO, [(&raw mut info) as u64, 0, 0, 0, 0, 0]) };
    if answer.is_err() {
        return Status::default();
    }
    let has = |flag: u8| info.flags & flag != 0;
    let unused = Unused::from_number(info.speed).filter(|_| info.state == abi::STATE_ADAPTER_UNUSED);
    Status {
        state: match info.state {
            abi::STATE_BLOCKED => State::NoCable,
            state => match State::from_number(state).unwrap_or_default() {
                State::NoAddress if status6().leads_out() => State::Connected,
                state => state,
            },
        },
        adapter: String::from(info.adapter()),
        place: String::from(info.place()),
        mac: Mac(info.mac),
        link: Link {
            up: has(abi::LINK_UP),
            speed: if unused.is_none() { info.speed } else { 0 },
            full_duplex: has(abi::FULL_DUPLEX),
        },
        source: Source::from_number(info.source).unwrap_or_default(),
        address: has(abi::HAS_ADDRESS).then_some(Ipv4(info.address)),
        prefix: info.prefix,
        gateway: has(abi::HAS_GATEWAY).then_some(Ipv4(info.gateway)),
        dns: info.dns.iter().take(info.dns_count as usize).map(|&server| Ipv4(server)).collect(),
        dhcp_server: has(abi::HAS_DHCP_SERVER).then_some(Ipv4(info.dhcp_server)),
        lease: info.lease,
        lease_left: info.lease_left,
        computer_name: String::from(info.name()),
        counters: Counters {
            sent_frames: info.sent_frames,
            sent_bytes: info.sent_bytes,
            received_frames: info.received_frames,
            received_bytes: info.received_bytes,
            dropped: info.dropped,
        },
        clock: match info.clock {
            abi::CLOCK_SET => Clock::Set {
                server: Ipv4(info.clock_server),
                seconds_ago: info.clock_seconds_ago,
                zone_minutes: info.clock_zone_minutes,
            },
            abi::CLOCK_WAITING => Clock::Waiting,
            _ => Clock::Off,
        },
        automatic: has(abi::AUTOMATIC),
        released: has(abi::RELEASED),
        wifi_unused: has(abi::WIFI_UNUSED),
        unused,
        safe_mode: info.state == abi::STATE_SAFE_MODE,
        blocked: info.state == abi::STATE_BLOCKED,
    }
}

/// How the network stands where addresses have sixteen bytes. A system that does not know of them says that there are none.
pub fn status6() -> Status6 {
    let mut info = NetInfo6::default();
    // SAFETY: the kernel writes no more bytes to the address than are said, and it is that of a `NetInfo6` of this function.
    let answer = unsafe { sys::ask(call::NET_INFO6, [(&raw mut info) as u64, size_of::<NetInfo6>() as u64, 0, 0, 0, 0]) };
    if answer.is_err() {
        return Status6::default();
    }
    let has = |flag: u32| info.flags & flag != 0;
    let address = |own: &Address6| duffos_net::status::Address6 {
        address: Ipv6(own.address),
        prefix: own.prefix,
        state: match own.state {
            abi::SIX_CHECKED => State6::Checked,
            abi::SIX_TAKEN => State6::Taken,
            abi::SIX_OLD => State6::Old,
            _ => State6::Used,
        },
        valid_left: (own.valid_left != u32::MAX).then_some(own.valid_left),
    };
    Status6 {
        is_on: has(abi::SIX_ON),
        addresses: info.addresses.iter().take(info.address_count as usize).map(address).collect(),
        router: has(abi::SIX_ROUTER).then_some(Ipv6(info.router)),
        dns: info.dns.iter().take(info.dns_count as usize).map(|&server| Ipv6(server)).collect(),
        wants_dhcp: has(abi::SIX_WANTS_DHCP),
    }
}

/// Asks the DHCP server for the address anew and waits for its answer.
/// For the programs of the system. [`Error::NotAllowed`] where the address
/// is set by hand, [`Error::NoNetwork`] without a cable.
pub fn renew() -> Result<(), Error> {
    sys::ask_plain(call::NET_CONTROL, [abi::RENEW, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Gives the address back to the DHCP server. The computer then has none
/// and asks for none until [`renew`]. For the programs of the system.
pub fn release() -> Result<(), Error> {
    sys::ask_plain(call::NET_CONTROL, [abi::RELEASE, 0, 0, 0, 0, 0]).map(|_| ())
}

/// The addresses of a name, [`MAX_ADDRESSES`] at most. A text that is an
/// address already is answered without asking anybody.
/// [`Error::NameNotKnown`] if the name servers say there is no such name,
/// [`Error::TimedOut`] if none of them answers, [`Error::Blocked`] if the program may not go there.
///
/// The first time a program wants to go to a server, the system asks the user whether it may. That does not count
/// for the time it is given. A program that knows to which port it will connect calls [`resolve_for`]: then the user is
/// told what for.
pub fn resolve(name: &str, timeout_ms: u64) -> Result<Vec<Ipv4>, Error> {
    let mut addresses = [[0u8; 4]; MAX_ADDRESSES];
    let (name_at, name_len) = sys::span(name.as_bytes());
    // SAFETY: the kernel writes at most `MAX_ADDRESSES` addresses of four
    // bytes each, which is the size of the array.
    let count = unsafe {
        sys::ask(
            call::NET_RESOLVE,
            [name_at, name_len, addresses.as_mut_ptr() as u64, MAX_ADDRESSES as u64, timeout_ms, 0],
        )
    }?;
    Ok(addresses.iter().take(count as usize).map(|&address| Ipv4(address)).collect())
}

/// The addresses of a name like [`resolve`], for a program that wants to connect to this port there.
pub fn resolve_for(name: &str, port: u16, timeout_ms: u64) -> Result<Vec<Ipv4>, Error> {
    let of_four = |address| match address {
        IpAddress::V4(address) => Some(address),
        IpAddress::V6(_) => None,
    };
    let addresses: Vec<Ipv4> = resolve_all(name, port, timeout_ms)?.into_iter().filter_map(of_four).collect();
    // Whoever asks for a name takes the first address of it, so there is one if there is no error.
    if addresses.is_empty() { Err(Error::NameNotKnown) } else { Ok(addresses) }
}

/// The addresses of both kinds that a name has, [`MAX_ADDRESSES_OF_BOTH`] at most, in the order in which they are to be tried.
/// Those of sixteen bytes are only among them if the computer has a way there.
pub fn resolve_all(name: &str, port: u16, timeout_ms: u64) -> Result<Vec<IpAddress>, Error> {
    ask_for(name, port.into(), timeout_ms)
}

/// The same for somebody who asks his user now and then whether to go on: `None` if there is no answer yet after
/// `timeout_ms`, and then the same call of the same thread goes on waiting for it. Whoever does not want it any more says
/// so with [`give_up_name`], and does not hold up anybody who asks for another name.
pub fn look_for(name: &str, port: u16, timeout_ms: u64) -> Result<Option<Vec<IpAddress>>, Error> {
    let addresses = ask_for(name, u64::from(port) | abi::GOES_ON, timeout_ms)?;
    Ok(Some(addresses).filter(|addresses| !addresses.is_empty()))
}

/// Has nobody look any more for a name that this thread was looking for with [`look_for`].
pub fn give_up_name(name: &str) {
    // An answer that comes this very moment is of no use to anybody.
    let _ = ask_for(name, 0, 0);
}

fn ask_for(name: &str, port: u64, timeout_ms: u64) -> Result<Vec<IpAddress>, Error> {
    let mut addresses = [[0u8; 16]; MAX_ADDRESSES_OF_BOTH];
    let (name_at, name_len) = sys::span(name.as_bytes());
    // SAFETY: the kernel writes at most `MAX_ADDRESSES_OF_BOTH` addresses of sixteen
    // bytes each, which is the size of the array.
    let count = unsafe {
        sys::ask(
            call::NET_RESOLVE_ALL,
            [name_at, name_len, addresses.as_mut_ptr() as u64, MAX_ADDRESSES_OF_BOTH as u64, timeout_ms, port],
        )
    }?;
    Ok(addresses.iter().take(count as usize).map(|&address| IpAddress::from_mapped(address)).collect())
}

/// A place as the calls for both kinds of addresses have it.
fn place(address: IpAddress, port: u16) -> Endpoint6 {
    Endpoint6 { address: address.to_mapped(), port, reserved: [0; 6] }
}

fn end_of(place: &Endpoint6) -> (IpAddress, u16) {
    (IpAddress::from_mapped(place.address), place.port)
}

/// Sends one echo request to an address of either kind and waits for the answer. `number`
/// tells the requests of one series apart. [`Error::TimedOut`] if no
/// answer comes.
pub fn ping(address: impl Into<IpAddress>, number: u16, timeout_ms: u64) -> Result<Pong, Error> {
    let (to, mut reply) = (place(address.into(), 0), PingReply::default());
    // SAFETY: the kernel reads one `Endpoint6` at the first address and writes one `PingReply` to the second, which are
    // those of an `Endpoint6` and of a `PingReply` of this function.
    unsafe { sys::ask(call::NET_PING_TO, [(&raw const to) as u64, number as u64, timeout_ms, (&raw mut reply) as u64, 0, 0]) }?;
    Ok(Pong {
        // Nobody else can answer than who was asked.
        from: end_of(&to).0,
        micros: reply.micros,
        ttl: reply.ttl.min(255) as u8,
        bytes: reply.bytes,
    })
}

/// Reads one of the lists of [`call::NET_PEERS`].
fn peers(which: u64) -> Result<Vec<PeerRecord>, Error> {
    let mut room = 16 * size_of::<PeerRecord>();
    loop {
        let mut buffer = vec![0u8; room];
        let (buffer_at, buffer_len) = sys::span_mut(&mut buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which is this function's.
        let needed = unsafe { sys::ask(call::NET_PEERS, [which, buffer_at, buffer_len, 0, 0, 0]) }? as usize;
        if needed <= room {
            // A piece that is cut short at the end is no record, and
            // `from_bytes` passes over it.
            return Ok(buffer[..needed].chunks(size_of::<PeerRecord>()).filter_map(duffos_abi::from_bytes).collect());
        }
        // More than fitted: there is room for them the next time.
        room = needed + 4 * size_of::<PeerRecord>();
    }
}

/// The machines on the cable the system has heard from, in the order of
/// their addresses.
pub fn neighbours() -> Vec<Neighbour> {
    peers(abi::NEIGHBOURS)
        .unwrap_or_default()
        .into_iter()
        .map(|record| Neighbour {
            address: IpAddress::from_mapped(record.remote),
            mac: Mac(record.mac),
            age_seconds: record.age_seconds,
        })
        .collect()
}

/// What kind of a socket the number in a record stands for.
pub(crate) fn kind_of(kind: u8) -> SocketKind {
    match u64::from(kind) {
        abi::UDP => SocketKind::Udp,
        abi::PING => SocketKind::Ping,
        _ => SocketKind::Tcp,
    }
}

/// And what the socket is doing.
pub(crate) fn state_of(state: u8) -> SocketState {
    match state {
        abi::state::LISTENING => SocketState::Listening,
        abi::state::CONNECTING => SocketState::Connecting,
        abi::state::CONNECTED => SocketState::Connected,
        abi::state::CLOSING => SocketState::Closing,
        abi::state::BOUND => SocketState::Bound,
        _ => SocketState::Idle,
    }
}

/// Every socket and whose it is. For the programs of the system.
pub fn sockets() -> Result<Vec<SocketInfo>, Error> {
    Ok(peers(abi::SOCKETS)?
        .into_iter()
        .map(|record| SocketInfo {
            program: record.program,
            name: String::from(record.name()),
            kind: kind_of(record.kind),
            state: state_of(record.state),
            local: (IpAddress::from_mapped(record.local), record.local_port),
            remote: (record.remote != [0; 16]).then_some((IpAddress::from_mapped(record.remote), record.remote_port)),
        })
        .collect())
}

fn open(kind: u64) -> Result<u64, Error> {
    sys::ask_plain(call::SOCKET_OPEN, [kind, 0, 0, 0, 0, 0])
}

fn close(socket: u64) {
    let _ = sys::ask_plain(call::SOCKET_CLOSE, [socket, 0, 0, 0, 0, 0]);
}

/// A socket for a connection (TCP).
///
/// It is closed when it goes out of scope: the connection is ended in good
/// order, and what was sent before still goes out, as far as the other side takes
/// it soon ([`Tcp::flush`]).
#[derive(Debug)]
pub struct Tcp {
    socket: u64,
}

impl Tcp {
    /// Opens a socket that is connected to nothing yet.
    /// [`Error::TooManySockets`] if the program has [`MAX_SOCKETS`]
    /// already, [`Error::NoNetwork`] on a system without an adapter.
    pub fn open() -> Result<Tcp, Error> {
        open(abi::TCP).map(|socket| Tcp { socket })
    }

    /// The same for a program that wants to be reached at addresses of both kinds. Who has come says [`Tcp::accept_any`] then,
    /// and not [`Tcp::accept`].
    pub fn open_for_both() -> Result<Tcp, Error> {
        open(abi::TCP | abi::BOTH).map(|socket| Tcp { socket })
    }

    /// Asks for a name and connects to a port of the machine that has it, with whichever of its addresses answers. The name
    /// servers have `timeout_ms`, and all addresses together have it again ([`Tcp::connect_first`]). A name may be an address, too.
    ///
    /// The errors are those of [`resolve`] and, if no address answers, that of the last one.
    pub fn connect_by_name(name: &str, port: u16, timeout_ms: u64) -> Result<Tcp, Error> {
        Tcp::connect_first(&resolve_all(name, port, timeout_ms)?, port, timeout_ms).map(|(socket, _)| socket)
    }

    /// Connects to a port of the first of these addresses that answers, and says which one that is. They are tried in the
    /// order in which they stand, best the one of [`resolve_all`], and one that does not answer holds up the next one for two
    /// seconds at the most. All of them together have `timeout_ms`; the time in which the user is asked does not count.
    ///
    /// If none answers, the error is that of the last one.
    pub fn connect_first(addresses: &[IpAddress], port: u16, timeout_ms: u64) -> Result<(Tcp, IpAddress), Error> {
        let (mut left_ms, mut failure) = (timeout_ms, Error::NameNotKnown);
        for (index, &address) in addresses.iter().enumerate() {
            let patience_ms = patience_ms(left_ms, addresses.len() - 1 - index);
            let began_ms = time::uptime_ms();
            match Tcp::connect_any(address, port, patience_ms) {
                Err(error) if error != Error::Interrupted => failure = error,
                other => return other.map(|socket| (socket, address)),
            }
            left_ms -= time::uptime_ms().saturating_sub(began_ms).min(patience_ms);
        }
        Err(failure)
    }

    /// Opens a socket and connects it to a port of a machine with an address of either kind, as [`Tcp::connect`] does.
    /// [`Error::NoNetwork`] if this computer has no way to addresses of that kind.
    pub fn connect_any(address: impl Into<IpAddress>, port: u16, timeout_ms: u64) -> Result<Tcp, Error> {
        let mut socket = Tcp::open()?;
        socket.lead_to(address.into(), port, timeout_ms, 0)?;
        Ok(socket)
    }

    /// Connects the socket to a port of a machine, for somebody who asks his user now and then whether to go on: `false` if
    /// nobody has answered yet after `timeout_ms`, and then the same call goes on waiting for the same connection. Whoever does
    /// not want it any more lets go of the socket.
    pub fn go_on_to(&mut self, address: impl Into<IpAddress>, port: u16, timeout_ms: u64) -> Result<bool, Error> {
        self.lead_to(address.into(), port, timeout_ms, abi::GOES_ON).map(|waits| waits == 0)
    }

    fn lead_to(&mut self, address: IpAddress, port: u16, timeout_ms: u64, flags: u64) -> Result<u64, Error> {
        let to = place(address, port);
        // SAFETY: the kernel only reads the one `Endpoint6` at the address.
        unsafe { sys::ask(call::SOCKET_CONNECT_TO, [self.socket, (&raw const to) as u64, timeout_ms, flags, 0, 0]) }
    }

    /// Opens a socket and connects it to a port of a machine.
    /// [`Error::Refused`] if nothing listens there, [`Error::TimedOut`] if
    /// the machine does not answer.
    pub fn connect(address: Ipv4, port: u16, timeout_ms: u64) -> Result<Tcp, Error> {
        let mut socket = Tcp::open()?;
        socket.connect_to(address, port, timeout_ms)?;
        Ok(socket)
    }

    /// Connects the socket to a port of a machine. What it was connected
    /// to before is ended.
    pub fn connect_to(&mut self, address: Ipv4, port: u16, timeout_ms: u64) -> Result<(), Error> {
        sys::ask_plain(
            call::SOCKET_CONNECT,
            [self.socket, address.to_bits() as u64, port as u64, timeout_ms, 0, 0],
        )
        .map(|_| ())
    }

    /// Makes the socket wait on a port for a machine to connect.
    /// [`Error::PortInUse`] if another socket waits there already.
    ///
    /// The first time the system asks the user who may connect, and this returns when he has answered. The program is
    /// not told what he has said: if it is nobody, nobody comes.
    pub fn listen(&mut self, port: u16) -> Result<(), Error> {
        sys::ask_plain(call::SOCKET_LISTEN, [self.socket, port as u64, 0, 0, 0, 0]).map(|_| ())
    }

    /// Waits until a machine has connected to the listening socket, and
    /// says which. The socket then is that connection. After it has ended,
    /// [`Tcp::listen`] makes the socket wait for the next one.
    pub fn accept(&mut self, timeout_ms: u64) -> Result<(Ipv4, u16), Error> {
        let mut from = Endpoint::default();
        // SAFETY: the kernel writes one `Endpoint` to the address, which
        // is that of an `Endpoint` of this function.
        unsafe { sys::ask(call::SOCKET_ACCEPT, [self.socket, timeout_ms, (&raw mut from) as u64, 0, 0, 0]) }?;
        Ok((Ipv4(from.address), from.port))
    }

    /// The same for a socket that was opened with [`Tcp::open_for_both`].
    pub fn accept_any(&mut self, timeout_ms: u64) -> Result<(IpAddress, u16), Error> {
        let mut from = Endpoint6::default();
        // SAFETY: the kernel writes one `Endpoint6` to the address, which is that of an `Endpoint6` of this function.
        unsafe { sys::ask(call::SOCKET_ACCEPT_FROM, [self.socket, (&raw mut from) as u64, timeout_ms, 0, 0, 0]) }?;
        Ok(end_of(&from))
    }

    /// Sends bytes. Answers how many were taken, at least one: the rest
    /// has to be sent again. [`Error::ConnectionClosed`] if the connection
    /// is over.
    pub fn send(&mut self, bytes: &[u8], timeout_ms: u64) -> Result<usize, Error> {
        let (bytes_at, bytes_len) = sys::span(bytes);
        // SAFETY: the kernel only reads the bytes.
        unsafe { sys::ask(call::SOCKET_SEND, [self.socket, bytes_at, bytes_len, timeout_ms, 0, 0]) }.map(|sent| sent as usize)
    }

    /// Sends all of the bytes, waiting `timeout_ms` at the longest each
    /// time the connection has no room.
    pub fn send_all(&mut self, mut bytes: &[u8], timeout_ms: u64) -> Result<(), Error> {
        while !bytes.is_empty() {
            let sent = self.send(bytes, timeout_ms)?;
            bytes = &bytes[sent.min(bytes.len())..];
        }
        Ok(())
    }

    /// Waits until the other side has everything that was sent. After
    /// [`Tcp::send`] some of it may still wait for room there. A connection that is
    /// closed gives that five seconds, and is cut then: whoever wants to know that
    /// all of it has arrived asks here first. [`Error::TimedOut`] if it has not,
    /// [`Error::ConnectionClosed`] if it never will.
    pub fn flush(&mut self, timeout_ms: u64) -> Result<(), Error> {
        sys::ask_plain(call::SOCKET_FLUSH, [self.socket, timeout_ms, 0, 0, 0, 0]).map(|_| ())
    }

    /// Receives bytes into `buffer` and answers how many. Zero says that
    /// the other side has ended the connection and everything was read.
    pub fn receive(&mut self, buffer: &mut [u8], timeout_ms: u64) -> Result<usize, Error> {
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which the caller lent for it.
        unsafe { sys::ask(call::SOCKET_RECEIVE, [self.socket, buffer_at, buffer_len, timeout_ms, 0, 0]) }
            .map(|received| received as usize)
    }
}

impl Awaited for Tcp {
    fn place(&self) -> (u32, u32) {
        (poll::SOCKET, self.socket as u32)
    }
}

impl Drop for Tcp {
    fn drop(&mut self) {
        close(self.socket);
    }
}

/// A socket for datagrams (UDP).
///
/// It is closed when it goes out of scope; what was sent before still goes
/// out.
#[derive(Debug)]
pub struct Udp {
    socket: u64,
}

impl Udp {
    /// Opens a socket. It has no port yet: [`Udp::bind`] gives it one, and
    /// so does the first datagram it sends.
    pub fn open() -> Result<Udp, Error> {
        open(abi::UDP).map(|socket| Udp { socket })
    }

    /// The same for a program that knows addresses of both kinds. From whom something is says [`Udp::receive_any`] then, and
    /// not [`Udp::receive_from`].
    pub fn open_for_both() -> Result<Udp, Error> {
        open(abi::UDP | abi::BOTH).map(|socket| Udp { socket })
    }

    /// Takes a port to receive on; zero for any free one. Answers the
    /// port. [`Error::PortInUse`] if another socket has it.
    ///
    /// With a port that it names a program can be sent something by anybody, so the user is asked who may, as with
    /// [`Tcp::listen`]. With any free one it gets answers to what it has sent itself, and nobody is asked. Whoever has
    /// sent something that was let in can be answered without another question.
    pub fn bind(&mut self, port: u16) -> Result<u16, Error> {
        sys::ask_plain(call::SOCKET_BIND, [self.socket, port as u64, 0, 0, 0, 0]).map(|port| port as u16)
    }

    /// Sends the bytes as one datagram, [`MAX_DATAGRAM`] at most.
    ///
    /// The datagrams of a socket leave it one after the other. One to a machine in the own network that is not there
    /// holds up those behind it for some seconds, and then all that waits in the socket is given up.
    pub fn send_to(&mut self, bytes: &[u8], address: Ipv4, port: u16, timeout_ms: u64) -> Result<(), Error> {
        let (bytes_at, bytes_len) = sys::span(bytes);
        // SAFETY: the kernel only reads the bytes.
        unsafe {
            sys::ask(
                call::SOCKET_SEND,
                [self.socket, bytes_at, bytes_len, timeout_ms, address.to_bits() as u64, port as u64],
            )
        }
        .map(|_| ())
    }

    /// Sends the bytes as one datagram to an address of either kind, like [`Udp::send_to`]: at most [`MAX_DATAGRAM_SIX`] to one
    /// of sixteen bytes, and only with a socket that was opened with [`Udp::open_for_both`].
    pub fn send_any(&mut self, bytes: &[u8], address: impl Into<IpAddress>, port: u16, timeout_ms: u64) -> Result<(), Error> {
        let ((bytes_at, bytes_len), to) = (sys::span(bytes), place(address.into(), port));
        // SAFETY: the kernel only reads the bytes and the one `Endpoint6`.
        unsafe { sys::ask(call::SOCKET_SEND_TO, [self.socket, bytes_at, bytes_len, (&raw const to) as u64, timeout_ms, 0]) }.map(|_| ())
    }

    /// Receives one datagram, like [`Udp::receive_from`], from somebody with an address of either kind.
    pub fn receive_any(&mut self, buffer: &mut [u8], timeout_ms: u64) -> Result<(usize, IpAddress, u16), Error> {
        let mut from = Endpoint6::default();
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the buffer, which the caller lent for it, and one `Endpoint6`
        // to the other address, which is that of an `Endpoint6` of this function.
        let received =
            unsafe { sys::ask(call::SOCKET_RECEIVE_FROM, [self.socket, buffer_at, buffer_len, (&raw mut from) as u64, timeout_ms, 0]) }?;
        let (address, port) = end_of(&from);
        Ok((received as usize, address, port))
    }

    /// Receives one datagram into `buffer`, cut if the buffer is too
    /// small. Answers how many bytes were written, and where the datagram
    /// came from.
    pub fn receive_from(&mut self, buffer: &mut [u8], timeout_ms: u64) -> Result<(usize, Ipv4, u16), Error> {
        let mut from = Endpoint::default();
        let (buffer_at, buffer_len) = sys::span_mut(buffer);
        // SAFETY: the kernel writes at most `buffer_len` bytes to the
        // buffer, which the caller lent for it, and one `Endpoint` to the
        // other address, which is that of an `Endpoint` of this function.
        let received = unsafe {
            sys::ask(
                call::SOCKET_RECEIVE,
                [self.socket, buffer_at, buffer_len, timeout_ms, (&raw mut from) as u64, 0],
            )
        }?;
        Ok((received as usize, Ipv4(from.address), from.port))
    }
}

impl Awaited for Udp {
    fn place(&self) -> (u32, u32) {
        (poll::SOCKET, self.socket as u32)
    }
}

impl Drop for Udp {
    fn drop(&mut self) {
        close(self.socket);
    }
}

/// The words for an error of the network: what the system says for it, in the
/// language in use.
pub fn describe(error: Error) -> &'static str {
    tr(error.message())
}
