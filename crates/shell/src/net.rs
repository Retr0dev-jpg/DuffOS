//! What the commands for the network share: why something did not work, the
//! way from a name to an address, and the words where there is no network.
//!
//! The commands themselves, `ipconfig`, `ping`, `nslookup`, `arp`, `netstat`,
//! `firewall` and `curl`, are in `commands/`. They have the names such commands have in
//! Windows, and say what they find in the words of DuffOS. Like every
//! command they reach the system through [`crate::Env`] only, so the tests
//! of this crate run them against a network that is made up.

use alloc::string::String;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, say, t};
use duffos_net::{IpAddress, State, Status};

use crate::output::Output;

/// Why something on the network did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetError {
    /// No adapter, no cable or no address.
    NoNetwork,
    /// The name servers say that there is no such name.
    NameNotKnown,
    /// The computer knows no name server to ask.
    NoNameServer,
    /// Nobody answered in time.
    TimedOut,
    /// The other computer does not take connections on that port.
    Refused,
    /// The connection is over.
    Closed,
    /// The user asked to stop (Ctrl+C).
    Interrupted,
    /// The system does not let this be done: the address is set by hand
    /// and cannot be renewed or given back.
    NotAllowed,
    /// Anything else, in the words of the system.
    Other(String),
}

impl Say for NetError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NetError::NoNetwork => say!(to, "the network is not connected"),
            NetError::NameNotKnown => say!(to, "no computer of that name is known"),
            NetError::NoNameServer => say!(to, "the computer knows no name server to ask"),
            NetError::TimedOut => say!(to, "no answer came in time"),
            NetError::Refused => say!(to, "the other computer refused the connection"),
            NetError::Closed => say!(to, "the connection was closed"),
            NetError::Interrupted => say!(to, "stopped"),
            NetError::NotAllowed => say!(to, "the system does not allow it"),
            NetError::Other(words) => Plain(words).say(to),
        }
    }
}

/// How long a name may take: long enough for the second name server to
/// be asked when the first one is silent.
pub(crate) const NAME_MS: u64 = 12_000;
/// A wait is made of steps of this length, so that Ctrl+C is seen.
pub(crate) const STEP_MS: u64 = 200;

/// What the commands that need the network say when there is none.
/// `true` if there is one.
pub(crate) fn connected(status: &Status, output: &mut Output<'_>) -> bool {
    if status.state == State::Connected {
        return true;
    }
    output.failure(&Word(status.sentence()));
    false
}

/// A wait has ended because the user asked to stop. The request is taken
/// from where it waits, so that the command ends like one that saw Ctrl+C
/// itself.
pub(crate) fn interrupted(output: &mut Output<'_>) {
    let _ = output.stopped();
}

/// The address a word of the command line stands for: itself, or the first of those that the
/// name servers say, which is of the kind that is tried first. Says why not, and returns `None`, if there is none.
pub(crate) fn address_of(name: &str, output: &mut Output<'_>) -> Option<IpAddress> {
    if let Some(address) = IpAddress::parse(name) {
        return Some(address);
    }
    match output.env().net_resolve(name, NAME_MS) {
        Ok(addresses) => match addresses.first() {
            Some(&address) => Some(address),
            None => {
                output.error(name, &NetError::NameNotKnown);
                None
            }
        },
        Err(NetError::Interrupted) => {
            interrupted(output);
            None
        }
        Err(NetError::TimedOut) => {
            output.error(name, &Word(t!("no name server answered")));
            None
        }
        Err(error) => {
            output.error(name, &error);
            None
        }
    }
}
