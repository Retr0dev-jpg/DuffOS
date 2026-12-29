//! The network: its state, the machines on it, and sockets.

use crate::{Plain, SystemInfo};

/// Numbers of the calls of the network.
pub mod net {
    /// For [`crate::call::NET_CONTROL`]: ask the DHCP server anew.
    pub const RENEW: u64 = 1;
    /// For [`crate::call::NET_CONTROL`]: give the address back.
    pub const RELEASE: u64 = 2;

    /// A socket for a connection (TCP).
    pub const TCP: u64 = 1;
    /// A socket for datagrams (UDP).
    pub const UDP: u64 = 2;
    /// Not a socket of a program: an echo request that waits for its
    /// answer. Only in a [`crate::SocketRecord`].
    pub const PING: u64 = 3;
    /// Added to [`TCP`] or [`UDP`]: the program knows what to make of addresses of sixteen bytes. Without it nobody who has one
    /// comes to the socket: the program could not be told who that is. Such a socket is asked with the calls that know both
    /// kinds, [`crate::call::SOCKET_ACCEPT_FROM`], [`crate::call::SOCKET_SEND_TO`] and [`crate::call::SOCKET_RECEIVE_FROM`].
    pub const BOTH: u64 = 1 << 8;
    /// Added to the port of [`crate::call::NET_RESOLVE_ALL`], and behind the milliseconds of
    /// [`crate::call::SOCKET_CONNECT_TO`]: when the time is over, the name is still looked for, and the connection still
    /// made. The program can ask its user meanwhile whether to go on, and the same call once more goes on waiting.
    pub const GOES_ON: u64 = 1 << 16;

    /// The lists of [`crate::call::NET_PEERS`]: the machines on the cable, and the sockets.
    pub const NEIGHBOURS: u64 = 1;
    pub const SOCKETS: u64 = 2;

    /// How many sockets a program can have.
    pub const MAX_SOCKETS: usize = 8;
    /// The most bytes one datagram carries.
    pub const MAX_DATAGRAM: usize = 1472;
    /// The most bytes one carries to an address of sixteen bytes. So much gets through every network on the way: no router cuts
    /// what is longer into pieces, as they do with the others.
    pub const MAX_DATAGRAM_SIX: usize = 1232;
    /// The most addresses [`crate::call::NET_RESOLVE`] gives for a name.
    pub const MAX_ADDRESSES: usize = 4;
    /// The most addresses [`crate::call::NET_RESOLVE_ALL`] gives for a name, of both kinds together.
    pub const MAX_ADDRESSES_OF_BOTH: usize = 8;
    /// The bytes an echo request carries.
    pub const PING_BYTES: usize = 32;

    /// What a [`crate::SocketRecord`] says its socket is doing.
    pub mod state {
        /// Open, and nothing more.
        pub const IDLE: u8 = 0;
        /// Waiting for a machine to connect.
        pub const LISTENING: u8 = 1;
        /// Connecting.
        pub const CONNECTING: u8 = 2;
        /// Connected.
        pub const CONNECTED: u8 = 3;
        /// Ending the connection.
        pub const CLOSING: u8 = 4;
        /// UDP: has a port to receive on.
        pub const BOUND: u8 = 5;
    }

    /// Flags of a [`crate::NetInfo`].
    pub const LINK_UP: u8 = 1 << 0;
    pub const FULL_DUPLEX: u8 = 1 << 1;
    pub const HAS_ADDRESS: u8 = 1 << 2;
    pub const HAS_GATEWAY: u8 = 1 << 3;
    pub const HAS_DHCP_SERVER: u8 = 1 << 4;
    /// The address is asked for from a DHCP server, not set by hand.
    pub const AUTOMATIC: u8 = 1 << 5;
    /// The address was given back; none is asked for until it is renewed.
    pub const RELEASED: u8 = 1 << 6;
    /// The computer has an adapter for Wi-Fi, which the system has no driver
    /// for. It says nothing about the adapter the rest of the record is about.
    pub const WIFI_UNUSED: u8 = 1 << 7;

    /// A state of a [`crate::NetInfo`]: the network was not started, because the system is
    /// in safe mode. Who does not know this one takes it for a computer without an
    /// adapter.
    pub const STATE_SAFE_MODE: u32 = 4;
    /// A state of a [`crate::NetInfo`]: the computer has the adapter the record names, and it is not
    /// used. `speed` says why: 1 there is no driver for it, 2 its registers are not where one looks for
    /// them, 3 or cannot be mapped, 4 it sleeps and does not wake, 5 it does not answer in memory or use the
    /// bus, 6 it does not come out of its reset, 7 it has no address, 8 there is no memory for its rings, 9 it
    /// does not use them, 10 nobody could be made to look after it. Who does not know this state takes it for
    /// a computer without an adapter.
    pub const STATE_ADAPTER_UNUSED: u32 = 5;
    /// A state of a [`crate::NetInfo`]: the firewall blocks everything, and nothing goes over the cable. Who does not
    /// know this one takes it for a computer without an adapter.
    pub const STATE_BLOCKED: u32 = 6;

    /// The clock of a [`crate::NetInfo`]: the time from the network is
    /// switched off, no server has answered yet, or it is set.
    pub const CLOCK_OFF: u32 = 0;
    pub const CLOCK_WAITING: u32 = 1;
    pub const CLOCK_SET: u32 = 2;

    /// Flags of a [`crate::NetInfo6`]: the computer has such addresses where a router offers them. Without this one that is
    /// switched off, or there is no network.
    pub const SIX_ON: u32 = 1 << 0;
    /// There is a router that hands on what goes out of the own network. It is the one in the record.
    pub const SIX_ROUTER: u32 = 1 << 1;
    /// The router gives out no addresses by itself, and would have them asked for from a DHCP server, which the system does
    /// not do.
    pub const SIX_WANTS_DHCP: u32 = 1 << 2;

    /// What an [`crate::Address6`] says of its address: it is being found out whether somebody else has it, it is in use,
    /// others have it, or it is in use only for what has begun with it.
    pub const SIX_CHECKED: u8 = 0;
    pub const SIX_USED: u8 = 1;
    pub const SIX_TAKEN: u8 = 2;
    pub const SIX_OLD: u8 = 3;
}

/// The state of the network, as [`crate::call::NET_INFO`] writes it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct NetInfo {
    /// What went over the cable since the system started.
    pub sent_frames: u64,
    pub sent_bytes: u64,
    pub received_frames: u64,
    pub received_bytes: u64,
    /// Frames that could not be taken or sent.
    pub dropped: u64,
    /// How far the network has come: 0 no adapter, 1 no cable, 2 no
    /// address, 3 connected, [`net::STATE_SAFE_MODE`], [`net::STATE_ADAPTER_UNUSED`] or
    /// [`net::STATE_BLOCKED`].
    pub state: u32,
    /// Who gave the address: 0 nobody, 1 a DHCP server, 2 the user.
    pub source: u32,
    /// Megabits a second. In the state [`net::STATE_ADAPTER_UNUSED`] why it is not used.
    pub speed: u32,
    /// How long the address was given for, and how much of that is left,
    /// in seconds; zero where that does not apply.
    pub lease: u32,
    pub lease_left: u32,
    /// One of [`net::CLOCK_OFF`], [`net::CLOCK_WAITING`], [`net::CLOCK_SET`].
    pub clock: u32,
    /// How long ago the clock was set, in seconds.
    pub clock_seconds_ago: u32,
    /// What the clock shows ahead of UTC, in minutes.
    pub clock_zone_minutes: i32,
    /// Lengths of the three texts at the end, in bytes.
    pub adapter_len: u32,
    pub place_len: u32,
    pub name_len: u32,
    /// How many of `dns` are name servers.
    pub dns_count: u32,
    pub address: [u8; 4],
    pub gateway: [u8; 4],
    pub dhcp_server: [u8; 4],
    /// The server the clock was set from.
    pub clock_server: [u8; 4],
    pub dns: [[u8; 4]; 3],
    /// The address of the adapter.
    pub mac: [u8; 6],
    /// The mask, as the number of bits it leaves standing.
    pub prefix: u8,
    /// Flags of [`net`]: [`net::LINK_UP`] and the ones after it.
    pub flags: u8,
    /// What the adapter is.
    pub adapter: [u8; 48],
    /// Where the adapter is on the PCI bus.
    pub place: [u8; 12],
    /// The name of the computer.
    pub name: [u8; 64],
}

// SAFETY: integers and arrays of them, one behind the other; the test
// `plain_structures_have_no_gaps` adds them up.
unsafe impl Plain for NetInfo {}

impl NetInfo {
    /// A record with nothing in it: no adapter.
    pub const fn empty() -> Self {
        Self {
            sent_frames: 0,
            sent_bytes: 0,
            received_frames: 0,
            received_bytes: 0,
            dropped: 0,
            state: 0,
            source: 0,
            speed: 0,
            lease: 0,
            lease_left: 0,
            clock: 0,
            clock_seconds_ago: 0,
            clock_zone_minutes: 0,
            adapter_len: 0,
            place_len: 0,
            name_len: 0,
            dns_count: 0,
            address: [0; 4],
            gateway: [0; 4],
            dhcp_server: [0; 4],
            clock_server: [0; 4],
            dns: [[0; 4]; 3],
            mac: [0; 6],
            prefix: 0,
            flags: 0,
            adapter: [0; 48],
            place: [0; 12],
            name: [0; 64],
        }
    }

    fn text(field: &[u8], len: u32) -> &str {
        let len = (len as usize).min(field.len());
        core::str::from_utf8(&field[..len]).unwrap_or("")
    }

    /// What the adapter is, as text.
    pub fn adapter(&self) -> &str {
        Self::text(&self.adapter, self.adapter_len)
    }

    /// Where the adapter is, as text.
    pub fn place(&self) -> &str {
        Self::text(&self.place, self.place_len)
    }

    /// The name of the computer.
    pub fn name(&self) -> &str {
        Self::text(&self.name, self.name_len)
    }

    /// Puts the three texts into the record, each cut where its field ends.
    pub fn set_texts(&mut self, adapter: &str, place: &str, name: &str) {
        self.adapter_len = SystemInfo::put_text(&mut self.adapter, adapter);
        self.place_len = SystemInfo::put_text(&mut self.place, place);
        self.name_len = SystemInfo::put_text(&mut self.name, name);
    }
}

/// An address of sixteen bytes that the computer has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Address6 {
    pub address: [u8; 16],
    /// For how many seconds more it is good; `u32::MAX` if there is no end.
    pub valid_left: u32,
    /// The mask, as the number of bits it leaves standing.
    pub prefix: u8,
    /// One of [`net::SIX_CHECKED`], [`net::SIX_USED`], [`net::SIX_TAKEN`], [`net::SIX_OLD`].
    pub state: u8,
    pub reserved: [u8; 2],
}

// SAFETY: as above.
unsafe impl Plain for Address6 {}

/// The state of the network where addresses have sixteen bytes, as [`crate::call::NET_INFO6`] writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct NetInfo6 {
    /// Flags of [`net`]: [`net::SIX_ON`] and the ones after it.
    pub flags: u32,
    /// How many of `addresses` and of `dns` there are.
    pub address_count: u32,
    pub dns_count: u32,
    pub reserved: u32,
    pub router: [u8; 16],
    /// The name servers that routers have named.
    pub dns: [[u8; 16]; 2],
    /// The address that is good on this cable only comes first, and then those in use.
    pub addresses: [Address6; 6],
}

// SAFETY: as above.
unsafe impl Plain for NetInfo6 {}

/// A machine and a port of it, as the calls for sockets write it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Endpoint {
    pub address: [u8; 4],
    pub port: u16,
    pub reserved: u16,
}

// SAFETY: as above.
unsafe impl Plain for Endpoint {}

/// A machine and a port of it, with an address of either kind. One of four bytes has its usual form in it,
/// `::ffff:a.b.c.d`, and is the same machine as with the calls that know no other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Endpoint6 {
    pub address: [u8; 16],
    pub port: u16,
    /// Zeros.
    pub reserved: [u8; 6],
}

// SAFETY: as above.
unsafe impl Plain for Endpoint6 {}

/// The answer to an echo request, as [`crate::call::NET_PING`] writes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PingReply {
    /// How long the answer took, in millionths of a second.
    pub micros: u32,
    /// How many more routers the answer could have passed.
    pub ttl: u32,
    /// How many bytes came back.
    pub bytes: u32,
    /// Who answered. Zeros if he has an address of sixteen bytes: it is the one that was asked.
    pub from: [u8; 4],
}

// SAFETY: as above.
unsafe impl Plain for PingReply {}

/// A machine on the cable, as [`crate::call::NET_NEIGHBOURS`] tells of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct NeighbourRecord {
    pub address: [u8; 4],
    /// The address of its adapter.
    pub mac: [u8; 6],
    pub reserved: [u8; 2],
    /// How long ago the system last heard from it, in seconds.
    pub age_seconds: u32,
}

// SAFETY: as above.
unsafe impl Plain for NeighbourRecord {}

/// A socket, as [`crate::call::NET_SOCKETS`] tells of it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SocketRecord {
    /// The number of the program it belongs to; zero for the system.
    pub program: u32,
    pub local_port: u16,
    /// Zero where there is no other end.
    pub remote_port: u16,
    pub local: [u8; 4],
    pub remote: [u8; 4],
    /// [`net::TCP`], [`net::UDP`] or [`net::PING`].
    pub kind: u8,
    /// One of [`net::state`].
    pub state: u8,
    /// Length of the name that follows, in bytes.
    pub name_len: u8,
    pub reserved: u8,
    /// What the program is called.
    pub name: [u8; SocketRecord::NAME_BYTES],
}

// SAFETY: as above.
unsafe impl Plain for SocketRecord {}

impl SocketRecord {
    /// The longest name a record holds, in bytes; a longer one is cut.
    pub const NAME_BYTES: usize = 28;

    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self {
            program: 0,
            local_port: 0,
            remote_port: 0,
            local: [0; 4],
            remote: [0; 4],
            kind: 0,
            state: 0,
            name_len: 0,
            reserved: 0,
            name: [0; Self::NAME_BYTES],
        }
    }

    /// The name as text.
    pub fn name(&self) -> &str {
        let len = (self.name_len as usize).min(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }

    /// Puts a name into the record, cut where the field ends.
    pub fn set_name(&mut self, name: &str) {
        self.name_len = SystemInfo::put_text(&mut self.name, name) as u8;
    }
}

/// A machine on the cable or a socket, as [`crate::call::NET_PEERS`] tells of it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct PeerRecord {
    /// The end on this computer. Zeros for a machine on the cable, and for a socket that was opened with [`net::BOTH`] as long as
    /// it has no other end.
    pub local: [u8; 16],
    /// The machine, or the other end of the socket; zeros where there is none.
    pub remote: [u8; 16],
    pub local_port: u16,
    pub remote_port: u16,
    /// The number of the program that the socket belongs to.
    pub program: u32,
    /// [`net::TCP`], [`net::UDP`] or [`net::PING`]. Zero for a machine on the cable.
    pub kind: u8,
    /// One of [`net::state`].
    pub state: u8,
    /// Length of the name at the end, in bytes.
    pub name_len: u8,
    /// The address of the adapter of a machine on the cable.
    pub mac: [u8; 6],
    pub reserved: [u8; 3],
    /// How long ago the system last heard from that machine, in seconds.
    pub age_seconds: u32,
    /// What the program is called.
    pub name: [u8; SocketRecord::NAME_BYTES],
}

// SAFETY: as above.
unsafe impl Plain for PeerRecord {}

impl PeerRecord {
    /// A record with nothing in it, for the kernel to fill.
    pub const fn empty() -> Self {
        Self {
            local: [0; 16],
            remote: [0; 16],
            local_port: 0,
            remote_port: 0,
            program: 0,
            kind: 0,
            state: 0,
            name_len: 0,
            mac: [0; 6],
            reserved: [0; 3],
            age_seconds: 0,
            name: [0; SocketRecord::NAME_BYTES],
        }
    }

    /// The name as text.
    pub fn name(&self) -> &str {
        let len = (self.name_len as usize).min(self.name.len());
        core::str::from_utf8(&self.name[..len]).unwrap_or("")
    }
}
