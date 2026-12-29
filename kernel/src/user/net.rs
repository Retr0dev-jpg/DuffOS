//! The network, as programs reach it: the state, names, echo requests and
//! sockets.
//!
//! The calls here check what a program passed and copy bytes between its
//! memory and the kernel's; the work is done by [`crate::net`]. Whoever wants to go
//! somewhere is judged first ([`reach`]): when he asks for a name, connects, sends to somebody he
//! names, or sends an echo request. That can take as long as the user needs for an answer, and nothing is locked or
//! sent before it is there. The program's own patience begins after it. A call that
//! waits ends early, with [`Error::Interrupted`], when its program is
//! being ended or its user wants it to stop (see [`stopped`]). What a
//! program has open when it ends is closed by [`closed`], which the end of
//! every program passes through.
//!
//! Most of them there are twice: with addresses of four bytes, as programs have known them since the first release, and with
//! those of either kind, in a record ([`Endpoint6`]). Both come to the same function. An address of four bytes in such a
//! record is that one ([`IpAddress::from_mapped`]), so what the firewall has to say is about the machine and not about how somebody has written it.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::{
    ConnectionRecord, DateTime, Endpoint, Endpoint6, Error, KeptOutRecord, NetInfo, NetworkRecord, PingReply, Plain,
    TrafficRecord, firewall as abi_firewall, net as abi,
};
use duffos_guard::asks::Word;
use duffos_guard::firewall::Network;
use duffos_guard::reach::{Host, Protocol};
use duffos_kcore::rtc;
use duffos_net::{IpAddress, Ipv4, State};

use super::Process;
use super::access::{check, copy_out, record_in, records_out, text_in};
use crate::net::firewall::{self, KeptOut};
use crate::net::names::{self, Kinds};
use crate::net::sockets::End;
use crate::net::{self, ClockNow, address, six, sockets, whereabouts};
use crate::rights::entrance;
use crate::rights::reach::{self, To};
use crate::room::{self, NoMemory};
use crate::rights;

/// The most bytes one call hands to a connection or takes from one. A
/// program that has more calls again.
const MAX_BYTES: usize = 32 * 1024;

fn system_only(process: &Process) -> Result<(), Error> {
    if process.is_system() { Ok(()) } else { Err(Error::NotAllowed) }
}

/// Whether a call that waits for the network, or for sound, is to give up: its program
/// is being ended, or the user asked it to stop what it is doing (Ctrl+C
/// in its main window, or that window is to be closed). The program finds that
/// request among its events afterwards.
pub(super) fn stopped(process: &Process) -> bool {
    process.is_killed() || process.windows.main().is_some_and(|window| window.wants_interrupt())
}

fn no_memory(_: NoMemory) -> Error {
    Error::NoMemory
}

fn socket_id(value: u64) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::NoSuchSocket)
}

fn port(value: u64) -> Result<u16, Error> {
    u16::try_from(value).map_err(|_| Error::BadArgument)
}

/// An address that came as a number with its first byte highest.
fn address_of(value: u64) -> Result<Ipv4, Error> {
    u32::try_from(value).map(Ipv4::from_bits).map_err(|_| Error::BadArgument)
}

/// A place that came as a record: a machine with an address of either kind, and a port of it.
fn place_of(process: &Process, address: u64) -> Result<End, Error> {
    let place: Endpoint6 = record_in(process, address, size_of::<Endpoint6>() as u64)?;
    if place.reserved != [0; 6] {
        return Err(Error::BadArgument);
    }
    Ok((IpAddress::from_mapped(place.address), place.port))
}

/// Writes down a place as the calls for both kinds have it.
fn place_out(process: &Process, buffer: u64, (address, port): End) -> Result<(), Error> {
    let place = Endpoint6 { address: address.to_mapped(), port, reserved: [0; 6] };
    copy_out(process, buffer, duffos_abi::bytes_of(&place))
}

/// The same for a program that knows addresses of four bytes only. A socket of it has no other.
fn endpoint_out(process: &Process, buffer: u64, place: Option<End>) -> Result<(), Error> {
    let endpoint = match place {
        Some((IpAddress::V4(address), port)) => Endpoint { address: address.0, port, reserved: 0 },
        _ => Endpoint::default(),
    };
    copy_out(process, buffer, duffos_abi::bytes_of(&endpoint))
}

/// The state of the network where addresses have sixteen bytes. Answers how many bytes there are of it.
pub(super) fn info6(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let info = six::info();
    let bytes = duffos_abi::bytes_of(&info);
    let fits = usize::try_from(buffer_len).unwrap_or(usize::MAX).min(bytes.len());
    copy_out(process, buffer, &bytes[..fits])?;
    Ok(bytes.len() as u64)
}

/// The state of the network.
pub(super) fn info(process: &Process, buffer: u64) -> Result<u64, Error> {
    let now = net::info();
    let mut info = NetInfo::empty();
    info.sent_frames = now.counters.sent_frames;
    info.sent_bytes = now.counters.sent_bytes;
    info.received_frames = now.counters.received_frames;
    info.received_bytes = now.counters.received_bytes;
    info.dropped = now.counters.dropped;
    // With an address of the other kind alone there is nothing here that a program could do with this record.
    info.state = if now.state == State::Connected && now.address.is_none() { State::NoAddress } else { now.state }.number();
    info.source = now.source.number();
    info.speed = now.link.speed;
    info.lease = now.lease;
    info.lease_left = now.lease_left();
    match now.clock {
        ClockNow::Off => info.clock = abi::CLOCK_OFF,
        ClockNow::Waiting | ClockNow::Failed => info.clock = abi::CLOCK_WAITING,
        ClockNow::Set { server, at_ms, zone } => {
            info.clock = abi::CLOCK_SET;
            info.clock_seconds_ago = u32::try_from(net::millis().saturating_sub(at_ms) / 1000).unwrap_or(u32::MAX);
            info.clock_zone_minutes = zone.0;
            info.clock_server = server.0;
        }
    }
    info.dns_count = now.dns_count as u32;
    for (to, from) in info.dns.iter_mut().zip(&now.dns[..now.dns_count]) {
        *to = from.0;
    }
    info.mac = now.mac.0;
    info.prefix = now.prefix;
    if now.link.up {
        info.flags |= abi::LINK_UP;
    }
    if now.link.full_duplex {
        info.flags |= abi::FULL_DUPLEX;
    }
    if let Some(address) = now.address {
        info.flags |= abi::HAS_ADDRESS;
        info.address = address.0;
    }
    if let Some(gateway) = now.gateway {
        info.flags |= abi::HAS_GATEWAY;
        info.gateway = gateway.0;
    }
    if let Some(server) = now.dhcp_server {
        info.flags |= abi::HAS_DHCP_SERVER;
        info.dhcp_server = server.0;
    }
    if now.automatic {
        info.flags |= abi::AUTOMATIC;
    }
    if now.released {
        info.flags |= abi::RELEASED;
    }
    if now.safe_mode {
        info.state = abi::STATE_SAFE_MODE;
    }
    if now.wifi_unused {
        info.flags |= abi::WIFI_UNUSED;
    }
    if now.blocked {
        info.state = abi::STATE_BLOCKED;
    }
    if let Some(why) = now.unused {
        info.state = abi::STATE_ADAPTER_UNUSED;
        info.speed = why.number();
    }
    let place = now.place.map(|place| alloc::format!("{place}")).unwrap_or_default();
    info.set_texts(now.adapter.as_str(), &place, now.name.as_str());
    copy_out(process, buffer, duffos_abi::bytes_of(&info))?;
    Ok(0)
}

/// Asks the DHCP server anew, or gives the address back.
pub(super) fn control(process: &Process, what: u64) -> Result<u64, Error> {
    // The address is that of the whole computer.
    rights::administrator(process)?;
    let stop = || stopped(process);
    match what {
        abi::RENEW => address::renew(&stop)?,
        abi::RELEASE => address::release(&stop)?,
        _ => return Err(Error::BadArgument),
    }
    Ok(0)
}

/// The addresses of a name.
pub(super) fn resolve(
    process: &Process,
    name: u64,
    name_len: u64,
    buffer: u64,
    holds: u64,
    milliseconds: u64,
) -> Result<u64, Error> {
    let name = text_in(process, name, name_len)?;
    let holds = usize::try_from(holds).unwrap_or(usize::MAX).min(abi::MAX_ADDRESSES);
    check(process, buffer, holds * 4, true)?;
    let addresses = lookup(process, &name, None, Kinds::OfFour, milliseconds, false)?;
    let of_four = addresses.iter().filter_map(|address| match address {
        IpAddress::V4(address) => Some(address.0),
        IpAddress::V6(_) => None,
    });
    let bytes: Vec<[u8; 4]> = of_four.take(holds).collect();
    copy_out(process, buffer, bytes.as_flattened())?;
    Ok(bytes.len() as u64)
}

/// The addresses of a name, sixteen bytes each. `on` is the port that the program wants to connect to there, or zero,
/// and with it can stand that the program comes back if there is no answer in time.
pub(super) fn resolve_all(
    process: &Process,
    name: u64,
    name_len: u64,
    buffer: u64,
    holds: u64,
    milliseconds: u64,
    on: u64,
) -> Result<u64, Error> {
    let name = text_in(process, name, name_len)?;
    let goes_on = on & abi::GOES_ON != 0;
    let on = Some(port(on & !abi::GOES_ON)?).filter(|port| *port != 0);
    let holds = usize::try_from(holds).unwrap_or(usize::MAX).min(abi::MAX_ADDRESSES_OF_BOTH);
    check(process, buffer, holds * 16, true)?;
    let addresses = lookup(process, &name, on, Kinds::Both, milliseconds, goes_on)?;
    // If there is not room for all, those of sixteen bytes leave half of it for the others.
    let is_six = |address: &IpAddress| matches!(address, IpAddress::V6(_));
    let of_six = addresses.iter().filter(|address| is_six(address)).count();
    let mut six_left = holds.saturating_sub(addresses.len() - of_six).max(holds / 2);
    let fits = |address: &&IpAddress| {
        let has_room = !is_six(address) || six_left > 0;
        six_left = six_left.saturating_sub(usize::from(is_six(address)));
        has_room
    };
    let bytes: Vec<[u8; 16]> = addresses.iter().filter(fits).take(holds).map(|address| address.to_mapped()).collect();
    copy_out(process, buffer, bytes.as_flattened())?;
    Ok(bytes.len() as u64)
}

/// The addresses of a name, if the program may go to that computer: whoever asks for a name tells it to somebody. The user
/// is asked once for it, whatever kinds of addresses it has, and however often the program comes back for the answer.
/// With `goes_on` there are none if nobody has answered in time. Without that, and without time, nobody is asked: the
/// program wants to know no more what it was waiting for.
fn lookup(
    process: &Process,
    name: &str,
    port: Option<u16>,
    kinds: Kinds,
    milliseconds: u64,
    goes_on: bool,
) -> Result<Vec<IpAddress>, Error> {
    let name = match Host::read(name).ok_or(Error::BadArgument)? {
        Host::Name(name) => name,
        // Nobody is asked for it, and it is judged when the program goes there.
        Host::Address(address) => {
            rights::socket(process)?;
            let address = address.plain();
            let is_of_use = kinds == Kinds::Both || matches!(address, IpAddress::V4(_));
            return if is_of_use { Ok(Vec::from([address])) } else { Err(Error::NameNotKnown) };
        }
    };
    let asked = names::taken_up(process.id(), name.as_str(), kinds);
    if asked.is_none() {
        if milliseconds == 0 && !goes_on {
            return Err(Error::TimedOut);
        }
        reach::go(process, To::Name(&name), port, None)?;
    }
    let addresses = names::resolve(process.id(), (name.as_str(), asked), kinds, milliseconds, goes_on, &|| stopped(process))?;
    if !addresses.is_empty() {
        reach::has_learned(process, &name, &addresses)?;
    }
    Ok(addresses)
}

/// One echo request, and its answer.
pub(super) fn ping(process: &Process, address: u64, number: u64, milliseconds: u64, buffer: u64) -> Result<u64, Error> {
    ask_for_an_echo(process, address_of(address)?.into(), number, milliseconds, buffer)
}

pub(super) fn ping_to(process: &Process, place: u64, number: u64, milliseconds: u64, buffer: u64) -> Result<u64, Error> {
    let (address, port) = place_of(process, place)?;
    if port != 0 {
        return Err(Error::BadArgument);
    }
    ask_for_an_echo(process, address, number, milliseconds, buffer)
}

fn ask_for_an_echo(process: &Process, address: IpAddress, number: u64, milliseconds: u64, buffer: u64) -> Result<u64, Error> {
    check(process, buffer, size_of::<PingReply>(), true)?;
    let is_own = sockets::answers_itself(address);
    if is_own {
        // Nothing goes over the cable. The system answers itself.
        rights::permission(process, Word::Network)?;
    } else {
        reach::go(process, To::Address(address), None, None)?;
        process.standing().way().own().program().uses(abi::PING_BYTES, 0);
    }
    let pong = sockets::ping(process.id(), &process.name, address, is_own, number as u16, milliseconds, &|| stopped(process))?;
    process.standing().way().own().program().uses(0, pong.bytes as usize);
    let reply = PingReply {
        micros: pong.micros,
        ttl: pong.ttl as u32,
        bytes: pong.bytes,
        from: if let IpAddress::V4(from) = pong.from { from.0 } else { [0; 4] },
    };
    copy_out(process, buffer, duffos_abi::bytes_of(&reply))?;
    Ok(0)
}

/// The machines on the cable the system has heard from.
pub(super) fn neighbours(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    rights::permission(process, Word::Network)?;
    records_out(process, &sockets::neighbours(), buffer, buffer_len)
}

/// The same, or every socket, with addresses of both kinds.
pub(super) fn peers(process: &Process, what: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let records = match what {
        abi::NEIGHBOURS => {
            rights::permission(process, Word::Network)?;
            sockets::all_neighbours()
        }
        abi::SOCKETS => {
            system_only(process)?;
            sockets::all()
        }
        _ => return Err(Error::BadArgument),
    };
    records_out(process, &records, buffer, buffer_len)
}

/// Every socket and whose it is.
pub(super) fn all_sockets(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    system_only(process)?;
    records_out(process, &sockets::list(), buffer, buffer_len)
}

pub(super) fn open(process: &Process, kind: u64) -> Result<u64, Error> {
    rights::socket(process)?;
    sockets::open(process.id(), &process.name, kind, process.standing().way().clone()).map(u64::from)
}

/// With a port of its own a program can be found by others. With any that is free, port 0, it gets
/// its answers there, as whoever connects does.
pub(super) fn bind(process: &Process, socket: u64, to: u64) -> Result<u64, Error> {
    let (socket, to) = (socket_id(socket)?, port(to)?);
    let door = match to {
        // Nothing goes out by that, and only answers come in.
        0 => {
            rights::socket(process)?;
            None
        }
        _ => {
            sockets::can_bind(process.id(), socket, to)?;
            Some(entrance::opens(process, to, Protocol::Udp)?)
        }
    };
    process.standing().way().own().program().uses(0, 0);
    sockets::bind(process.id(), socket, to, door).map(u64::from)
}

pub(super) fn connect(process: &Process, socket: u64, address: u64, to: u64, milliseconds: u64) -> Result<u64, Error> {
    connect_with(process, socket_id(socket)?, (address_of(address)?.into(), port(to)?), milliseconds, false)
}

pub(super) fn connect_to(process: &Process, socket: u64, place: u64, milliseconds: u64, flags: u64) -> Result<u64, Error> {
    if flags & !abi::GOES_ON != 0 {
        return Err(Error::BadArgument);
    }
    connect_with(process, socket_id(socket)?, place_of(process, place)?, milliseconds, flags != 0)
}

/// Answers 1 if the time is over, and the program comes back to go on waiting.
fn connect_with(process: &Process, socket: u32, to: End, milliseconds: u64, goes_on: bool) -> Result<u64, Error> {
    let (address, port) = to;
    if port == 0 || !address.is_host() {
        return Err(Error::BadArgument);
    }
    if !goes_on || !sockets::is_connecting(process.id(), socket, to) {
        sockets::can_connect(process.id(), socket)?;
        let pass = reach::go(process, To::Address(address), Some(port), Some(Protocol::Tcp))?;
        process.standing().way().own().program().uses(0, 0);
        sockets::connect(process.id(), socket, to, pass)?;
    }
    let stands = sockets::stands(process.id(), socket, milliseconds, goes_on, &|| stopped(process))?;
    Ok(u64::from(!stands))
}

/// The program waits for others there from now on, whether anybody may come or not: that the user has said no it does not
/// learn.
pub(super) fn listen(process: &Process, socket: u64, on: u64) -> Result<u64, Error> {
    let (socket, on) = (socket_id(socket)?, port(on)?);
    sockets::can_listen(process.id(), socket, on)?;
    let door = entrance::opens(process, on, Protocol::Tcp)?;
    process.standing().way().own().program().uses(0, 0);
    sockets::listen(process.id(), socket, on, door)?;
    Ok(0)
}

pub(super) fn accept(process: &Process, socket: u64, milliseconds: u64, buffer: u64) -> Result<u64, Error> {
    let socket = socket_id(socket)?;
    rights::accept(process)?;
    check(process, buffer, size_of::<Endpoint>(), true)?;
    // Before anybody is let in who could not be named here.
    sockets::is_for_four_only(process.id(), socket)?;
    let from = sockets::accept(process.id(), socket, milliseconds, &|| stopped(process))?;
    endpoint_out(process, buffer, Some(from))?;
    Ok(0)
}

pub(super) fn accept_from(process: &Process, socket: u64, place: u64, milliseconds: u64) -> Result<u64, Error> {
    rights::accept(process)?;
    check(process, place, size_of::<Endpoint6>(), true)?;
    let from = sockets::accept(process.id(), socket_id(socket)?, milliseconds, &|| stopped(process))?;
    place_out(process, place, from)?;
    Ok(0)
}

pub(super) fn send(
    process: &Process,
    socket: u64,
    bytes: u64,
    bytes_len: u64,
    milliseconds: u64,
    address: u64,
    to: u64,
) -> Result<u64, Error> {
    let to = match (address, to) {
        // Whoever answers on a connection that he may have may answer. To say who is to get it is another matter.
        (0, 0) => None,
        (address, to) => Some((address_of(address)?.into(), port(to)?)),
    };
    send_with(process, socket_id(socket)?, bytes, bytes_len, milliseconds, to)
}

pub(super) fn send_to(process: &Process, socket: u64, bytes: u64, bytes_len: u64, place: u64, milliseconds: u64) -> Result<u64, Error> {
    send_with(process, socket_id(socket)?, bytes, bytes_len, milliseconds, Some(place_of(process, place)?))
}

fn send_with(
    process: &Process,
    socket: u32,
    bytes: u64,
    bytes_len: u64,
    milliseconds: u64,
    to: Option<End>,
) -> Result<u64, Error> {
    // A connection takes a part and says how much; a datagram that is
    // longer than this is too long anyway.
    let length = usize::try_from(bytes_len).map_err(|_| Error::BadAddress)?.min(MAX_BYTES);
    let mut data = room::zeros(length).map_err(|_| Error::NoMemory)?;
    process.with_memory(|memory| if memory.space.read(bytes, &mut data) { Ok(()) } else { Err(Error::BadAddress) })?;
    if let Some((address, on)) = to {
        while !sockets::is_passed(process.id(), socket, (address, on), data.len())? {
            let pass = reach::go(process, To::Address(address), Some(on), Some(Protocol::Udp))?;
            sockets::passes(process.id(), socket, (address, on), pass)?;
        }
    }
    let sent = sockets::send(process.id(), socket, &data, milliseconds, to, &|| stopped(process))?;
    process.standing().way().own().program().uses(sent, 0);
    Ok(sent as u64)
}

pub(super) fn receive(
    process: &Process,
    socket: u64,
    buffer: u64,
    buffer_len: u64,
    milliseconds: u64,
    from: u64,
) -> Result<u64, Error> {
    let socket = socket_id(socket)?;
    if from != 0 {
        check(process, from, size_of::<Endpoint>(), true)?;
        sockets::is_for_four_only(process.id(), socket)?;
    }
    let (taken, sender) = receive_with(process, socket, buffer, buffer_len, milliseconds)?;
    if from != 0 {
        endpoint_out(process, from, sender)?;
    }
    Ok(taken)
}

pub(super) fn receive_from(
    process: &Process,
    socket: u64,
    buffer: u64,
    buffer_len: u64,
    place: u64,
    milliseconds: u64,
) -> Result<u64, Error> {
    check(process, place, size_of::<Endpoint6>(), true)?;
    let (taken, sender) = receive_with(process, socket_id(socket)?, buffer, buffer_len, milliseconds)?;
    // On a connection everything comes from the one other end.
    place_out(process, place, sender.unwrap_or((IpAddress::V4(Ipv4::UNSPECIFIED), 0)))?;
    Ok(taken)
}

/// Receives, and says how many bytes there were and from whom a datagram came.
fn receive_with(
    process: &Process,
    socket: u32,
    buffer: u64,
    buffer_len: u64,
    milliseconds: u64,
) -> Result<(u64, Option<End>), Error> {
    // As long as nobody has said that it may go somewhere, or that somebody may come to it, there is nothing to take.
    rights::socket(process)?;
    let length = usize::try_from(buffer_len).map_err(|_| Error::BadAddress)?.min(MAX_BYTES);
    // Checked before anything is taken off the socket: bytes that cannot
    // be handed over would be lost.
    check(process, buffer, length, true)?;
    let mut data = room::zeros(length).map_err(|_| Error::NoMemory)?;
    let (taken, sender) = sockets::receive(process.id(), socket, &mut data, milliseconds, &|| stopped(process))?;
    process.standing().way().own().program().uses(0, taken);
    copy_out(process, buffer, &data[..taken])?;
    Ok((taken as u64, sender))
}

pub(super) fn flush(process: &Process, socket: u64, milliseconds: u64) -> Result<u64, Error> {
    sockets::flush(process.id(), socket_id(socket)?, milliseconds, &|| stopped(process))?;
    Ok(0)
}

pub(super) fn close(process: &Process, socket: u64) -> Result<u64, Error> {
    sockets::close(process.id(), socket_id(socket)?)?;
    Ok(0)
}

/// One of the lists of the firewall. Each record is whole; those there is no room for are left out.
pub(super) fn firewall_list(process: &Process, which: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    // They say where the user goes.
    system_only(process)?;
    let mut list = List { bytes: Vec::new(), room: buffer_len, fits: 0 };
    match which {
        abi_firewall::PROGRAMS => list.programs().map_err(no_memory)?,
        abi_firewall::CONNECTIONS => {
            sockets::connections(|record, texts| {
                let [name, host, place] = lengths(texts);
                list.push(&ConnectionRecord { name_len: name, host_len: host, place_len: place, ..record }, &texts)
            })
            .map_err(no_memory)?;
        }
        abi_firewall::KEPT_OUT => list.kept_out().map_err(no_memory)?,
        abi_firewall::NETWORKS => list.networks().map_err(no_memory)?,
        _ => return Err(Error::BadArgument),
    }
    copy_out(process, buffer, &list.bytes[..list.fits])?;
    Ok(list.bytes.len() as u64)
}

/// The records of a list, one behind the other.
struct List {
    bytes: Vec<u8>,
    /// So many bytes the program has room for, and so many of these it gets: whole records.
    room: u64,
    fits: usize,
}

/// How many bytes each of these texts has, as a record says it. None of them is longer than a path can be.
fn lengths(texts: [&str; 3]) -> [u16; 3] {
    texts.map(|text| text.len() as u16)
}

impl List {
    /// Adds a record with the texts behind it, up to the next multiple of eight.
    fn push<T: Plain>(&mut self, record: &T, texts: &[&str]) -> Result<(), NoMemory> {
        let length: usize = size_of::<T>() + texts.iter().map(|text| text.len()).sum::<usize>();
        let end = self.bytes.len() + length.next_multiple_of(8);
        self.bytes.try_reserve(end - self.bytes.len())?;
        self.bytes.extend_from_slice(duffos_abi::bytes_of(record));
        texts.iter().for_each(|text| self.bytes.extend_from_slice(text.as_bytes()));
        self.bytes.resize(end, 0);
        if end as u64 <= self.room {
            self.fits = end;
        }
        Ok(())
    }

    fn programs(&mut self) -> Result<(), NoMemory> {
        let mut open = Vec::new();
        sockets::connections(|_, [_, _, place]| room::push(&mut open, String::from(place)))?;
        for program in firewall::programs()? {
            let flags = [
                (program.runs(), abi_firewall::RUNS),
                (program.comes_with_the_system(), abi_firewall::OF_THE_SYSTEM),
                (program.is_ruled_for_now(), abi_firewall::FOR_NOW),
            ];
            let record = TrafficRecord {
                sent: program.sent(),
                received: program.received(),
                flags: flags.iter().filter(|(is_so, _)| *is_so).fold(0, |flags, (_, flag)| flags | flag),
                connections: open.iter().filter(|place| *place == program.place()).count() as u32,
                name_len: program.name().len() as u16,
                place_len: program.place().len() as u16,
                reserved: 0,
            };
            self.push(&record, &[program.name(), program.place()])?;
        }
        Ok(())
    }

    fn networks(&mut self) -> Result<(), NoMemory> {
        if let Some(here) = whereabouts::here() {
            let flags = [
                (here.kind == Network::Home, abi_firewall::HOME),
                (here.is_said, abi_firewall::SAID),
                (here.place.is_some(), abi_firewall::IS_KNOWN),
            ];
            let record = NetworkRecord {
                address: here.own.address.to_mapped(),
                prefix: here.own.prefix,
                flags: flags.iter().filter(|(is_so, _)| *is_so).fold(0, |flags, (_, flag)| flags | flag),
                router: here.place.map_or([0; 6], |place| place.router().0),
            };
            self.push(&record, &[])?;
        }
        Ok(())
    }

    fn kept_out(&mut self) -> Result<(), NoMemory> {
        for KeptOut { program, attempt, times, last } in firewall::all_kept_out()? {
            let texts = [program.name(), attempt.host.as_deref().unwrap_or(""), program.place()];
            let [name_len, host_len, place_len] = lengths(texts);
            let came_in = if attempt.has_come_in { abi_firewall::CAME_IN } else { 0 };
            let record = KeptOutRecord {
                last: last.map(as_told).unwrap_or_default(),
                address: attempt.address.map_or([0; 16], IpAddress::to_mapped),
                times,
                port: attempt.port,
                kind: attempt.kind,
                flags: came_in | if attempt.is_local { abi_firewall::LOCAL } else { 0 },
                name_len,
                host_len,
                place_len,
                reserved: 0,
            };
            self.push(&record, &texts)?;
        }
        Ok(())
    }
}

/// A date as the calls tell it.
fn as_told(date: rtc::DateTime) -> DateTime {
    let rtc::DateTime { year, month, day, hour, minute, second } = date;
    DateTime { year, month, day, hour, minute, second, valid: 1 }
}

/// Ends a connection, or forgets what was kept out.
pub(super) fn firewall_control(process: &Process, what: u64, value: u64) -> Result<u64, Error> {
    system_only(process)?;
    match (what, value) {
        (abi_firewall::END, number) => sockets::end(number)?,
        (abi_firewall::FORGET, 0) => firewall::forget_kept_out(),
        _ => return Err(Error::BadArgument),
    }
    Ok(0)
}

/// Closes what a program had open on the network: it has ended. Returns
/// how many sockets that were.
pub(super) fn closed(process: &Process) -> usize {
    sockets::close_all(process.id())
}
