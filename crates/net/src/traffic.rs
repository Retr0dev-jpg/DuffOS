//! What the firewall tells of the programs and the network: how much each of them has sent and received, the
//! connections there are, and what it has kept them from.

use alloc::string::String;

use crate::addr6::IpAddress;
use crate::firewall::Open;
use crate::network::Place as Whereabouts;
use crate::peers::{SocketKind, SocketState};
use crate::time::Date;

/// A program that has used the network since the start of the computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Traffic {
    pub name: String,
    /// Where the registry has its rules, below the branch of the user as below that of the computer.
    pub place: String,
    /// Bytes.
    pub sent: u64,
    pub received: u64,
    /// How many connections it has now.
    pub connections: u32,
    pub runs: bool,
    /// It comes with the system: where nothing was said it may go anywhere.
    pub is_of_the_system: bool,
    /// The user has said something about it that holds until it ends.
    pub has_rules_for_now: bool,
}

/// The other end of something: an address, and the name that the program was given it for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub host: Option<String>,
    pub address: Option<IpAddress>,
    /// Zero if nobody has said which.
    pub port: u16,
    /// It is in the own network.
    pub is_local: bool,
}

impl Place {
    /// The name, or the address if there is none, with the port: `api.chat.com:443`. Nothing if there is
    /// neither.
    pub fn shown(&self) -> Option<String> {
        let host = match (&self.host, self.address) {
            (Some(host), _) => host.clone(),
            (None, Some(address @ IpAddress::V6(_))) if self.port != 0 => alloc::format!("[{address}]"),
            (None, Some(address)) => alloc::format!("{address}"),
            (None, None) => return None,
        };
        Some(if self.port == 0 { host } else { alloc::format!("{host}:{}", self.port) })
    }
}

/// A connection, or a socket that waits for one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    /// What it is known by to whoever ends it.
    pub number: u64,
    /// The name of the program, its number, and where its rules are.
    pub name: String,
    pub program: u32,
    pub rules: String,
    pub kind: SocketKind,
    pub state: SocketState,
    pub to: Place,
    pub local_port: u16,
    /// For whom it is open, if it waits for others there: by the rules. In a public network nobody comes in all the same.
    pub open: Option<Open>,
    /// Somebody else has begun it.
    pub has_come_in: bool,
    pub sent: u64,
    pub received: u64,
    /// Since when it is there.
    pub seconds: u32,
}

/// Something that a program was kept from, or somebody who was kept from a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptOut {
    pub name: String,
    pub rules: String,
    /// Nothing if the program has not said how it wants to go there.
    pub kind: Option<SocketKind>,
    /// Where it wanted to go, or who wanted to come: then the port is the one here.
    pub to: Place,
    /// Somebody else wanted to come in.
    pub has_come_in: bool,
    pub times: u32,
    /// When it was the last time, if the computer knew that.
    pub last: Option<Date>,
}

/// A network that the computer is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Here {
    /// The address of the computer there, and how many bits of it are those of the network.
    pub address: IpAddress,
    pub prefix: u8,
    /// What it is known by. Nothing if its router cannot be told, and then nothing can be said about it.
    pub place: Option<Whereabouts>,
    pub is_home: bool,
    /// An administrator has said which of the two it is. One that nobody has said anything about is public.
    pub is_said: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_end_as_it_is_shown() {
        let address = |text| IpAddress::parse(text);
        let place = |host: Option<&str>, address, port| Place { host: host.map(String::from), address, port, is_local: false };
        for (place, expected) in [
            (place(Some("api.chat.com"), address("203.0.113.7"), 443), Some("api.chat.com:443")),
            (place(Some("api.chat.com"), None, 0), Some("api.chat.com")),
            (place(None, address("203.0.113.7"), 25), Some("203.0.113.7:25")),
            (place(None, address("203.0.113.7"), 0), Some("203.0.113.7")),
            (place(None, address("2001:db8::1"), 443), Some("[2001:db8::1]:443")),
            (place(None, address("2001:db8::1"), 0), Some("2001:db8::1")),
            (place(None, None, 80), None),
        ] {
            assert_eq!(place.shown().as_deref(), expected);
        }
    }
}
