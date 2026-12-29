//! What the firewall knows and the registry does not: how much each program has sent and received, the connections there
//! are, and what was kept from the programs. For the programs of the system: it says where the user goes.
//!
//! The rules themselves are in the registry, beside what else was said about each program, and so is the mode
//! ([`MODE`]). Whoever changes them writes them there, and the kernel goes by them at once.

use alloc::vec::Vec;

use duffos_abi::{ConnectionRecord, Error, KeptOutRecord, NetworkRecord, Plain, TrafficRecord, call, firewall as abi};
pub use duffos_net::firewall::{Network, Open};
pub use duffos_net::network::network_name;
pub use duffos_net::traffic::{Connection, Here, KeptOut, Place, Traffic};
use duffos_net::network::Place as Whereabouts;
use duffos_net::{IpAddress, Mac};
use duffos_net::time::Date;

use crate::net::{kind_of, state_of};
use crate::sys::{self, with_buffer};

/// Where the registry has what is done when no rule says anything: `ask`, `allowed` or `blocked`.
pub const MODE: &str = "system/firewall/mode";

/// The programs that have used the network since the start of the computer: those of whoever is signed in, and those of
/// the system. The one that did so last is the first.
pub fn programs() -> Result<Vec<Traffic>, Error> {
    with_buffer(call::FIREWALL_LIST, &[abi::PROGRAMS]).map(|bytes| programs_in(&bytes))
}

/// The connections there are, and the sockets that wait for something.
pub fn connections() -> Result<Vec<Connection>, Error> {
    with_buffer(call::FIREWALL_LIST, &[abi::CONNECTIONS]).map(|bytes| connections_in(&bytes))
}

/// What was kept from the programs, the last of it first.
pub fn kept_out() -> Result<Vec<KeptOut>, Error> {
    with_buffer(call::FIREWALL_LIST, &[abi::KEPT_OUT]).map(|bytes| kept_out_in(&bytes))
}

/// The networks the computer is in now, and whether each is one at home. An administrator says so in the registry, at the key
/// of its `place` with one of the words of [`network_name`].
pub fn networks() -> Result<Vec<Here>, Error> {
    with_buffer(call::FIREWALL_LIST, &[abi::NETWORKS]).map(|bytes| networks_in(&bytes))
}

/// Ends the connection with this number. [`Error::NotFound`] if it has ended already.
pub fn end(connection: u64) -> Result<(), Error> {
    sys::ask_plain(call::FIREWALL_CONTROL, [abi::END, connection, 0, 0, 0, 0]).map(|_| ())
}

/// Forgets what was kept from the programs.
pub fn forget_kept_out() -> Result<(), Error> {
    sys::ask_plain(call::FIREWALL_CONTROL, [abi::FORGET, 0, 0, 0, 0, 0]).map(|_| ())
}

/// Reads records with texts behind them. `lengths` says how long the texts of a record are, and `read` what it is.
/// A record that is cut short at the end is none.
fn records<R: Plain, T, const N: usize>(
    mut bytes: &[u8],
    lengths: impl Fn(&R) -> [u16; N],
    read: impl Fn(&R, [&str; N]) -> T,
) -> Vec<T> {
    let mut list = Vec::new();
    while let Some(record) = duffos_abi::from_bytes::<R>(bytes) {
        let mut at = size_of::<R>();
        let mut texts = [""; N];
        for (text, length) in texts.iter_mut().zip(lengths(&record)) {
            let end = at + usize::from(length);
            let Some(found) = bytes.get(at..end) else {
                return list;
            };
            *text = core::str::from_utf8(found).unwrap_or_default();
            at = end;
        }
        list.push(read(&record, texts));
        bytes = bytes.get(at.next_multiple_of(8)..).unwrap_or(&[]);
    }
    list
}

fn programs_in(bytes: &[u8]) -> Vec<Traffic> {
    let lengths = |record: &TrafficRecord| [record.name_len, record.place_len];
    records(bytes, lengths, |record, [name, place]| Traffic {
        name: name.into(),
        place: place.into(),
        sent: record.sent,
        received: record.received,
        connections: record.connections,
        runs: record.flags & abi::RUNS != 0,
        is_of_the_system: record.flags & abi::OF_THE_SYSTEM != 0,
        has_rules_for_now: record.flags & abi::FOR_NOW != 0,
    })
}

/// The other end of something, by what a record says of it.
fn place_of(host: &str, address: [u8; 16], port: u16, flags: u8) -> Place {
    Place {
        host: (!host.is_empty()).then(|| host.into()),
        address: (address != [0; 16]).then(|| IpAddress::from_mapped(address)),
        port,
        is_local: flags & abi::LOCAL != 0,
    }
}

fn connections_in(bytes: &[u8]) -> Vec<Connection> {
    let lengths = |record: &ConnectionRecord| [record.name_len, record.host_len, record.place_len];
    records(bytes, lengths, |record, [name, host, place]| Connection {
        number: record.number,
        name: name.into(),
        program: record.program,
        rules: place.into(),
        kind: kind_of(record.kind),
        state: state_of(record.state),
        to: place_of(host, record.address, record.port, record.flags),
        local_port: record.local_port,
        open: (record.flags & abi::WAITS != 0).then_some(Open {
            local: record.flags & abi::OPEN_TO_LOCAL != 0,
            internet: record.flags & abi::OPEN_TO_INTERNET != 0,
        }),
        has_come_in: record.flags & abi::CAME_IN != 0,
        sent: record.sent,
        received: record.received,
        seconds: record.seconds,
    })
}

fn kept_out_in(bytes: &[u8]) -> Vec<KeptOut> {
    let lengths = |record: &KeptOutRecord| [record.name_len, record.host_len, record.place_len];
    records(bytes, lengths, |record, [name, host, place]| {
        let last = record.last;
        KeptOut {
            name: name.into(),
            rules: place.into(),
            kind: (record.kind != 0).then(|| kind_of(record.kind)),
            to: place_of(host, record.address, record.port, record.flags),
            has_come_in: record.flags & abi::CAME_IN != 0,
            times: record.times,
            last: (last.valid != 0).then_some(Date {
                year: last.year,
                month: last.month,
                day: last.day,
                hour: last.hour,
                minute: last.minute,
                second: last.second,
            }),
        }
    })
}

fn networks_in(bytes: &[u8]) -> Vec<Here> {
    let (records, _) = bytes.as_chunks::<{ size_of::<NetworkRecord>() }>();
    let read = |record: NetworkRecord| {
        let address = IpAddress::from_mapped(record.address);
        let place = match address {
            _ if record.flags & abi::IS_KNOWN == 0 => None,
            IpAddress::V4(address) => Whereabouts::new(Mac(record.router), address, record.prefix),
            IpAddress::V6(_) => Whereabouts::of_router(Mac(record.router)),
        };
        let (is_home, is_said) = (record.flags & abi::HOME != 0, record.flags & abi::SAID != 0);
        Here { address, prefix: record.prefix, place, is_home, is_said }
    };
    records.iter().filter_map(|record| duffos_abi::from_bytes(record)).map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{Ipv4, SocketKind, SocketState};

    /// A record with its texts, as the kernel writes it.
    fn written<R: Plain>(record: &R, texts: &[&str]) -> Vec<u8> {
        let mut bytes = duffos_abi::bytes_of(record).to_vec();
        texts.iter().for_each(|text| bytes.extend(text.bytes()));
        bytes.resize(bytes.len().next_multiple_of(8), 0);
        bytes
    }

    #[test]
    fn the_lists_are_read_as_the_kernel_writes_them() {
        let texts = ["Chat", "permissions/files/00"];
        let [name_len, place_len] = texts.map(|text| text.len() as u16);
        let traffic = TrafficRecord { sent: 1200, received: 34_000, flags: abi::RUNS, connections: 1, name_len, place_len, reserved: 0 };
        let mut bytes = written(&traffic, &texts);
        assert_eq!(bytes.len(), TrafficRecord::record_len(texts.concat().len()));
        let curl = TrafficRecord { flags: abi::OF_THE_SYSTEM | abi::FOR_NOW, name_len: 0, place_len: 0, ..traffic };
        bytes.extend(written(&curl, &[]));
        let programs = programs_in(&bytes);
        assert_eq!(programs.len(), 2);
        assert_eq!((programs[0].name.as_str(), programs[0].place.as_str(), programs[0].runs), (texts[0], texts[1], true));
        assert_eq!((programs[0].sent, programs[0].received, programs[0].is_of_the_system), (1200, 34_000, false));
        assert_eq!((programs[1].is_of_the_system, programs[1].has_rules_for_now, programs[1].runs), (true, true, false));
        // One that is cut short is no program, and nothing is read behind it.
        assert_eq!(programs_in(&bytes[..TrafficRecord::HEADER + 3]), []);
        assert_eq!(programs_in(&bytes[..bytes.len() - 1]).len(), 1);

        let address = IpAddress::V4(Ipv4::new(203, 0, 113, 7));
        let texts = ["Chat", "api.chat.com", "x"];
        let [name_len, host_len, place_len] = texts.map(|text| text.len() as u16);
        let connection = ConnectionRecord {
            number: 1 << 40,
            address: address.to_mapped(),
            port: 443,
            local_port: 50_000,
            kind: 1,
            state: duffos_abi::net::state::CONNECTED,
            name_len,
            host_len,
            place_len,
            ..ConnectionRecord::default()
        };
        let waits = ConnectionRecord { address: [0; 16], port: 0, host_len: 0, flags: abi::CAME_IN | abi::LOCAL, ..connection };
        let found = connections_in(&[written(&connection, &texts), written(&waits, &["Chat", "", "x"])].concat());
        assert_eq!((found[0].number, found[0].kind, found[0].state), (1 << 40, SocketKind::Tcp, SocketState::Connected));
        assert_eq!((found[0].to.shown().as_deref(), found[0].local_port), (Some("api.chat.com:443"), 50_000));
        assert_eq!((found[0].to.address, found[0].has_come_in), (Some(address), false));
        assert_eq!((found[1].to.shown(), found[1].to.is_local, found[1].has_come_in), (None, true, true));
        assert_eq!((found[0].open, found[1].open), (None, None));
        let of = |flags| connections_in(&written(&ConnectionRecord { flags, ..connection }, &texts))[0].open;
        assert_eq!(of(abi::WAITS), Some(Open::default()));
        assert_eq!(of(abi::WAITS | abi::OPEN_TO_LOCAL), Some(Open { local: true, internet: false }));
        assert_eq!(of(abi::WAITS | abi::OPEN_TO_LOCAL | abi::OPEN_TO_INTERNET), Some(Open::EVERYBODY));

        let last = duffos_abi::DateTime { year: 2026, month: 12, day: 28, hour: 14, minute: 3, second: 9, valid: 1 };
        let kept = KeptOutRecord { last, address: [0; 16], times: 3, port: 443, kind: 0, name_len, host_len, place_len, ..KeptOutRecord::default() };
        let found = kept_out_in(&written(&kept, &texts));
        assert_eq!((found[0].kind, found[0].times, found[0].last.map(|last| last.minute)), (None, 3, Some(3)));
        assert_eq!((found[0].name.as_str(), found[0].to.shown().as_deref()), ("Chat", Some("api.chat.com:443")));
        // The clock did not know what time it was.
        let kept = KeptOutRecord { last: duffos_abi::DateTime::default(), kind: 2, ..kept };
        let found = kept_out_in(&written(&kept, &texts));
        assert_eq!((found[0].last, found[0].kind), (None, Some(SocketKind::Udp)));
    }
    #[test]
    fn a_network_is_known_by_its_router() {
        let address = IpAddress::V4(Ipv4::new(10, 77, 0, 50));
        let router = Mac([2, 0x4c, 0x41, 0x42, 0, 1]);
        let record = NetworkRecord { address: address.to_mapped(), prefix: 24, flags: abi::HOME | abi::SAID | abi::IS_KNOWN, router: router.0 };
        let unknown = NetworkRecord { flags: 0, router: [0; 6], ..record };
        let long = IpAddress::parse("2001:db8:77::5").unwrap();
        let alone = NetworkRecord { address: long.to_mapped(), prefix: 64, ..record };
        let found = networks_in(&[written(&record, &[]), written(&unknown, &[]), written(&alone, &[])].concat());
        let place = Whereabouts::new(router, Ipv4::new(10, 77, 0, 50), 24);
        assert_eq!(found[0], Here { address, prefix: 24, place, is_home: true, is_said: true });
        assert_eq!(found[1], Here { address, prefix: 24, place: None, is_home: false, is_said: false });
        assert_eq!(found[2], Here { address: long, prefix: 64, place: Whereabouts::of_router(router), is_home: true, is_said: true });
        assert_eq!(place.map(|place| place.key()).as_deref(), Some("system/firewall/networks/02-4c-41-42-00-01 10.77.0.0-24"));
    }
}
