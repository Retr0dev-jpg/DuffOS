//! What the system tells of the other machines and of the sockets of its
//! programs: an answer to an echo request, a neighbour on the cable, a
//! socket and whose it is.

use alloc::string::String;
use core::fmt;

use crate::addr::{Ipv4, Mac};

/// The bytes an echo request of DuffOS carries.
pub const PING_BYTES: usize = 32;

/// An answer to an echo request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pong {
    /// Who answered.
    pub from: Ipv4,
    /// How long the answer took, in microseconds.
    pub micros: u32,
    /// How many more routers the answer could have passed.
    pub ttl: u8,
    /// How many of the request's bytes came back.
    pub bytes: u32,
}

impl Pong {
    /// How long the answer took, as `ping` says it: "<1 ms", "12 ms".
    pub fn time(&self) -> String {
        match self.micros / 1000 {
            0 => String::from("<1 ms"),
            millis => alloc::format!("{millis} ms"),
        }
    }
}

/// A machine on the cable that the system has heard from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Neighbour {
    pub address: Ipv4,
    pub mac: Mac,
    /// How long ago it was last heard from, in seconds.
    pub age_seconds: u32,
}

/// What a socket is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketKind {
    Tcp,
    Udp,
    /// An echo request that waits for its answer.
    Ping,
}

impl SocketKind {
    pub const fn words(self) -> &'static str {
        match self {
            SocketKind::Tcp => "TCP",
            SocketKind::Udp => "UDP",
            SocketKind::Ping => "ICMP",
        }
    }
}

/// What a socket is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketState {
    Idle,
    Listening,
    Connecting,
    Connected,
    Closing,
    /// A datagram socket with a port to receive on.
    Bound,
}

impl SocketState {
    pub const fn words(self) -> &'static str {
        match self {
            SocketState::Idle => "idle",
            SocketState::Listening => "listening",
            SocketState::Connecting => "connecting",
            SocketState::Connected => "connected",
            SocketState::Closing => "closing",
            SocketState::Bound => "bound",
        }
    }
}

/// A socket of some program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketInfo {
    /// The number of the program that has it, and what the program is
    /// called.
    pub program: u32,
    pub name: String,
    pub kind: SocketKind,
    pub state: SocketState,
    /// The address and the port on this computer; port zero where it has
    /// none yet.
    pub local: (Ipv4, u16),
    /// The other side, where there is one.
    pub remote: Option<(Ipv4, u16)>,
}

/// An address with a port, as it is written: "10.77.0.50:49153". A socket
/// without a port yet shows a star in its place.
pub struct End(pub Ipv4, pub u16);

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.1 {
            0 => write!(f, "{}:*", self.0),
            port => write!(f, "{}:{port}", self.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_an_answer() {
        let pong = |micros| Pong {
            from: Ipv4::new(10, 77, 0, 1),
            micros,
            ttl: 64,
            bytes: 32,
        };
        assert_eq!(pong(0).time(), "<1 ms");
        assert_eq!(pong(999).time(), "<1 ms");
        assert_eq!(pong(1000).time(), "1 ms");
        assert_eq!(pong(12_700).time(), "12 ms");
    }

    #[test]
    fn an_end_as_it_is_written() {
        assert_eq!(End(Ipv4::new(10, 77, 0, 50), 49153).to_string(), "10.77.0.50:49153");
        assert_eq!(End(Ipv4::new(10, 77, 0, 50), 0).to_string(), "10.77.0.50:*");
    }

    #[test]
    fn kinds_and_states_have_words() {
        assert_eq!(SocketKind::Ping.words(), "ICMP");
        assert_eq!(SocketState::Bound.words(), "bound");
    }
}
