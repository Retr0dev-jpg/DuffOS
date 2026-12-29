//! The firewall, as far as programs of the system see it: who has gone where, and what was kept out.
//!
//! What was said about a program, where it may go and who may come to it, is in the registry, and whoever changes it
//! writes it there. The kernel looks at it again with every change. Here is what the registry does not know.

use crate::{DateTime, Plain};

/// Numbers of the calls of the firewall.
pub mod firewall {
    /// For [`crate::call::FIREWALL_LIST`]: the programs that have used the network since the start of the
    /// computer, a [`crate::TrafficRecord`] for each.
    pub const PROGRAMS: u64 = 1;
    /// The connections there are now, and the sockets that wait for others, a [`crate::ConnectionRecord`] for each.
    pub const CONNECTIONS: u64 = 2;
    /// What was kept in or out, the last of it first, a [`crate::KeptOutRecord`] for each.
    pub const KEPT_OUT: u64 = 3;
    /// The networks the computer is in now, a [`crate::NetworkRecord`] for each.
    pub const NETWORKS: u64 = 4;

    /// For [`crate::call::FIREWALL_CONTROL`]: end the connection with this number
    /// ([`crate::ConnectionRecord::number`]).
    pub const END: u64 = 1;
    /// Forget what was kept out. The value is zero.
    pub const FORGET: u64 = 2;

    /// Flags of a [`crate::TrafficRecord`]: it runs.
    pub const RUNS: u32 = 1 << 0;
    /// It comes with the system: where nothing was said it may go anywhere.
    pub const OF_THE_SYSTEM: u32 = 1 << 1;
    /// The user has said something about it that holds until it ends, and is not in the registry.
    pub const FOR_NOW: u32 = 1 << 2;

    /// Flags of a [`crate::ConnectionRecord`] and of a [`crate::KeptOutRecord`]: somebody else has begun it, or would
    /// have.
    pub const CAME_IN: u8 = 1 << 0;
    /// The other end is in the own network.
    pub const LOCAL: u8 = 1 << 1;

    /// Flags of a [`crate::ConnectionRecord`] alone: the program waits for others there, and by the rules those of the own
    /// network may come, or those of the Internet. In a public network nobody comes in all the same.
    pub const WAITS: u8 = 1 << 2;
    pub const OPEN_TO_LOCAL: u8 = 1 << 3;
    pub const OPEN_TO_INTERNET: u8 = 1 << 4;

    /// Flags of a [`crate::NetworkRecord`]: it is one at home. Without this one it is public.
    pub const HOME: u8 = 1 << 0;
    /// An administrator has said which of the two it is.
    pub const SAID: u8 = 1 << 1;
    /// The router can be told from others. Without this one nothing can be said about the network, and it is public.
    pub const IS_KNOWN: u8 = 1 << 2;
}

/// Bytes a record takes with texts of these lengths together behind it.
const fn with_texts(header: usize, text_len: usize) -> usize {
    header + text_len.div_ceil(8) * 8
}

/// A program and how much it has sent and received, as [`crate::call::FIREWALL_LIST`] writes it: this, then its name and
/// its place in UTF-8, one behind the other, then zero bytes up to the next multiple of eight.
///
/// The place is where the registry has its rules, below the branch of the user as below that of the computer:
/// `permissions/files/<48 digits>` for one with a record, whose value `reaches` they are, and
/// `firewall/system/curl.app` for one of the system, where they are themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct TrafficRecord {
    /// Bytes since the start of the computer, by all programs that are the same one.
    pub sent: u64,
    pub received: u64,
    /// [`firewall::RUNS`] and the ones after it.
    pub flags: u32,
    /// How many connections it has now.
    pub connections: u32,
    pub name_len: u16,
    pub place_len: u16,
    pub reserved: u32,
}

// SAFETY: integers, one behind the other; the test `plain_structures_have_no_gaps` adds
// them up.
unsafe impl Plain for TrafficRecord {}

impl TrafficRecord {
    /// Bytes in front of the two texts.
    pub const HEADER: usize = core::mem::size_of::<TrafficRecord>();

    /// Bytes one record takes with texts of these lengths together.
    pub const fn record_len(text_len: usize) -> usize {
        with_texts(Self::HEADER, text_len)
    }
}

/// A connection, or a socket that waits for one. Behind it are the name of the program, the name by which the program has
/// reached the other end (empty if it was given no name for it), and the place of the program, as in a
/// [`TrafficRecord`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ConnectionRecord {
    /// What [`firewall::END`] knows it by. No other connection gets it before the next start.
    pub number: u64,
    pub sent: u64,
    pub received: u64,
    /// The number of the program it belongs to; zero for the system.
    pub program: u32,
    /// Since when it is there, in seconds.
    pub seconds: u32,
    /// The other end, one of four bytes in the form `::ffff:a.b.c.d`. All zero where there is none.
    pub address: [u8; 16],
    pub port: u16,
    pub local_port: u16,
    /// [`crate::net::TCP`] or [`crate::net::UDP`].
    pub kind: u8,
    /// One of [`crate::net::state`].
    pub state: u8,
    /// [`firewall::CAME_IN`], [`firewall::LOCAL`], and [`firewall::WAITS`] with the ones after it.
    pub flags: u8,
    pub reserved: u8,
    pub name_len: u16,
    pub host_len: u16,
    pub place_len: u16,
    pub reserved2: u16,
}

// SAFETY: as above.
unsafe impl Plain for ConnectionRecord {}

impl ConnectionRecord {
    /// Bytes in front of the three texts.
    pub const HEADER: usize = core::mem::size_of::<ConnectionRecord>();

    /// Bytes one record takes with texts of these lengths together.
    pub const fn record_len(text_len: usize) -> usize {
        with_texts(Self::HEADER, text_len)
    }
}

/// Something that was kept out, or in: a program that wanted to go where it may not, or somebody who wanted to come to one.
/// Behind it are the same three texts as behind a [`ConnectionRecord`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct KeptOutRecord {
    /// When it was the last time.
    pub last: DateTime,
    /// The other end. All zero if the program did not get any further than to its name.
    pub address: [u8; 16],
    /// How often.
    pub times: u32,
    /// The port there, or the one here if it came in. Zero if the program has not said which.
    pub port: u16,
    /// [`crate::net::TCP`], [`crate::net::UDP`] or [`crate::net::PING`], or zero if the program has not said how.
    pub kind: u8,
    /// [`firewall::CAME_IN`] and [`firewall::LOCAL`].
    pub flags: u8,
    pub name_len: u16,
    pub host_len: u16,
    pub place_len: u16,
    pub reserved: u16,
}

// SAFETY: as above.
unsafe impl Plain for KeptOutRecord {}

impl KeptOutRecord {
    /// Bytes in front of the three texts.
    pub const HEADER: usize = core::mem::size_of::<KeptOutRecord>();

    /// Bytes one record takes with texts of these lengths together.
    pub const fn record_len(text_len: usize) -> usize {
        with_texts(Self::HEADER, text_len)
    }
}

/// A network the computer is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct NetworkRecord {
    /// The address of the computer in it, one of four bytes in the form `::ffff:a.b.c.d`.
    pub address: [u8; 16],
    /// How many bits at the front all addresses in it have in common, of the four bytes or of the sixteen.
    pub prefix: u8,
    /// [`firewall::HOME`] and the ones after it.
    pub flags: u8,
    /// The address of the adapter of the router.
    pub router: [u8; 6],
}

// SAFETY: as above.
unsafe impl Plain for NetworkRecord {}
