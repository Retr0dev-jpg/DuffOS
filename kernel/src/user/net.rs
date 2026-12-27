//! The network, as programs reach it: the state, names, echo requests and
//! sockets.
//!
//! The calls here check what a program passed and copy bytes between its
//! memory and the kernel's; the work is done by [`crate::net`]. A call that
//! waits ends early, with [`Error::Interrupted`], when its program is
//! being ended or its user wants it to stop (see [`stopped`]). What a
//! program has open when it ends is closed by [`closed`], which the end of
//! every program passes through.

use alloc::vec::Vec;

use duffos_abi::{Endpoint, Error, NeighbourRecord, NetInfo, PingReply, SocketRecord, net as abi};
use duffos_guard::asks::Word;
use duffos_net::Ipv4;

use super::Process;
use super::access::{check, copy_out, records_out, text_in};
use crate::net::{self, ClockNow, address, names, sockets};
use crate::{rights, room};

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

/// The state of the network.
pub(super) fn info(process: &Process, buffer: u64) -> Result<u64, Error> {
    let now = net::info();
    let mut info = NetInfo::empty();
    info.sent_frames = now.counters.sent_frames;
    info.sent_bytes = now.counters.sent_bytes;
    info.received_frames = now.counters.received_frames;
    info.received_bytes = now.counters.received_bytes;
    info.dropped = now.counters.dropped;
    info.state = now.state.number();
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
    rights::permission(process, Word::Network)?;
    let name = text_in(process, name, name_len)?;
    let holds = usize::try_from(holds).unwrap_or(usize::MAX).min(abi::MAX_ADDRESSES);
    check(process, buffer, holds * 4, true)?;
    let addresses = names::resolve(&name, milliseconds, &|| stopped(process))?;
    let mut bytes = Vec::new();
    for address in addresses.iter().take(holds) {
        bytes.extend_from_slice(&address.0);
    }
    copy_out(process, buffer, &bytes)?;
    Ok((bytes.len() / 4) as u64)
}

/// One echo request, and its answer.
pub(super) fn ping(process: &Process, address: u64, number: u64, milliseconds: u64, buffer: u64) -> Result<u64, Error> {
    rights::permission(process, Word::Network)?;
    let address = address_of(address)?;
    check(process, buffer, size_of::<PingReply>(), true)?;
    let pong = sockets::ping(process.id(), &process.name, address, number as u16, milliseconds, &|| stopped(process))?;
    let reply = PingReply {
        micros: pong.micros,
        ttl: pong.ttl as u32,
        bytes: pong.bytes,
        from: pong.from.0,
    };
    copy_out(process, buffer, duffos_abi::bytes_of(&reply))?;
    Ok(0)
}

/// The machines on the cable the system has heard from.
pub(super) fn neighbours(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    rights::permission(process, Word::Network)?;
    let records: Vec<NeighbourRecord> = sockets::neighbours();
    records_out(process, &records, buffer, buffer_len)
}

/// Every socket and whose it is.
pub(super) fn all_sockets(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    system_only(process)?;
    let records: Vec<SocketRecord> = sockets::list();
    records_out(process, &records, buffer, buffer_len)
}

pub(super) fn open(process: &Process, kind: u64) -> Result<u64, Error> {
    rights::socket(process)?;
    sockets::open(process.id(), &process.name, kind).map(u64::from)
}

/// With a port of its own a program can be found by others. With any that is free, port 0, it gets
/// its answers there, as whoever connects does.
pub(super) fn bind(process: &Process, socket: u64, to: u64) -> Result<u64, Error> {
    let to = port(to)?;
    rights::permission(process, if to == 0 { Word::Network } else { Word::NetworkListen })?;
    sockets::bind(process.id(), socket_id(socket)?, to).map(u64::from)
}

pub(super) fn connect(process: &Process, socket: u64, address: u64, to: u64, milliseconds: u64) -> Result<u64, Error> {
    rights::permission(process, Word::Network)?;
    sockets::connect(
        process.id(),
        socket_id(socket)?,
        address_of(address)?,
        port(to)?,
        milliseconds,
        &|| stopped(process),
    )?;
    Ok(0)
}

pub(super) fn listen(process: &Process, socket: u64, on: u64) -> Result<u64, Error> {
    rights::permission(process, Word::NetworkListen)?;
    sockets::listen(process.id(), socket_id(socket)?, port(on)?)?;
    Ok(0)
}

pub(super) fn accept(process: &Process, socket: u64, milliseconds: u64, buffer: u64) -> Result<u64, Error> {
    rights::permission(process, Word::NetworkListen)?;
    check(process, buffer, size_of::<Endpoint>(), true)?;
    let (address, port) = sockets::accept(process.id(), socket_id(socket)?, milliseconds, &|| stopped(process))?;
    let from = Endpoint {
        address: address.0,
        port,
        reserved: 0,
    };
    copy_out(process, buffer, duffos_abi::bytes_of(&from))?;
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
    let socket = socket_id(socket)?;
    // Whoever answers on a connection that he may have may answer. To say who is to get it is another
    // matter.
    if (address, to) != (0, 0) {
        rights::permission(process, Word::Network)?;
    }
    // A connection takes a part and says how much; a datagram that is
    // longer than this is too long anyway.
    let length = usize::try_from(bytes_len).map_err(|_| Error::BadAddress)?.min(MAX_BYTES);
    let mut data = room::zeros(length).map_err(|_| Error::NoMemory)?;
    process.with_memory(|memory| if memory.space.read(bytes, &mut data) { Ok(()) } else { Err(Error::BadAddress) })?;
    let to = match (address, to) {
        (0, 0) => None,
        (address, to) => Some((address_of(address)?, port(to)?)),
    };
    sockets::send(process.id(), socket, &data, milliseconds, to, &|| stopped(process)).map(|sent| sent as u64)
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
    let length = usize::try_from(buffer_len).map_err(|_| Error::BadAddress)?.min(MAX_BYTES);
    // Checked before anything is taken off the socket: bytes that cannot
    // be handed over would be lost.
    check(process, buffer, length, true)?;
    if from != 0 {
        check(process, from, size_of::<Endpoint>(), true)?;
    }
    let mut data = room::zeros(length).map_err(|_| Error::NoMemory)?;
    let (taken, sender) = sockets::receive(process.id(), socket, &mut data, milliseconds, &|| stopped(process))?;
    copy_out(process, buffer, &data[..taken])?;
    if from != 0 {
        let (address, port) = sender.unwrap_or_default();
        let sender = Endpoint {
            address: address.0,
            port,
            reserved: 0,
        };
        copy_out(process, from, duffos_abi::bytes_of(&sender))?;
    }
    Ok(taken as u64)
}

pub(super) fn flush(process: &Process, socket: u64, milliseconds: u64) -> Result<u64, Error> {
    sockets::flush(process.id(), socket_id(socket)?, milliseconds, &|| stopped(process))?;
    Ok(0)
}

pub(super) fn close(process: &Process, socket: u64) -> Result<u64, Error> {
    sockets::close(process.id(), socket_id(socket)?)?;
    Ok(0)
}

/// Closes what a program had open on the network: it has ended. Returns
/// how many sockets that were.
pub(super) fn closed(process: &Process) -> usize {
    sockets::close_all(process.id())
}
