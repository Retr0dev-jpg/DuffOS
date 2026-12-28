//! What the user is asked about a program and the network, and the rule that his answer is.

use super::{
    About, Goal, Host, IpAddress, Ports, Protocol, Reach, Rule, Rules, Said, Scope, Server, Subnet, Wish, judge, scope_of,
};

/// Where a program wants to go that nobody has said anything about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The name that it wants to reach, or an address that it was given no name for.
    pub host: Host,
    /// Where the name has led to, if that is known.
    pub address: Option<IpAddress>,
    /// Without one the answer is about all ports.
    pub port: Option<u16>,
    /// It is a device in the own network. A name can lead there that nobody has expected it of.
    pub is_local: bool,
    /// More than one machine there hears what is sent: everybody in the own network, or a group.
    pub is_for_many: bool,
}

/// What the user answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    No,
    /// To what was asked, and nothing else: this server, this device, or this port for the own network.
    This,
    /// To all of its kind: all of the Internet, all devices at home, or this port for anybody.
    All,
}

impl Asked {
    /// The question about this place, on a computer in these `networks`.
    pub fn new(host: Host, address: Option<IpAddress>, port: Option<u16>, networks: &[Subnet]) -> Asked {
        let there = match host {
            Host::Address(address) => Some(address),
            Host::Name(_) => address,
        };
        let is_local = there.is_some_and(|there| scope_of(there, networks) == Scope::Local);
        let is_for_many = there.is_some_and(|there| there.is_for_many() || networks.iter().any(|own| own.is_for_all(there)));
        Asked { host, address, port, is_local, is_for_many }
    }

    /// What the rules of the user and those of the administrators say to it now, on a computer in these `networks`.
    pub fn judged(&self, own: &Rules, common: &Rules, protocol: Option<Protocol>, networks: &[Subnet]) -> Said {
        let (name, address) = match &self.host {
            Host::Name(name) => (Some(name), self.address),
            Host::Address(address) => (None, Some(*address)),
        };
        let goal = match (address, name) {
            (Some(address), name) => Goal::Address { address, names: name.map_or(&[], core::slice::from_ref) },
            (None, Some(name)) => Goal::Name(name),
            // An address is there if there is no name.
            (None, None) => return Said::Nothing,
        };
        judge(own, common, Wish { goal, port: self.port, protocol }, networks)
    }

    /// The rule that the answer is. With it nobody is asked about the same again.
    pub fn rule(&self, choice: Choice) -> Rule {
        let one = || match &self.host {
            Host::Name(name) => Server::Named { name: name.clone(), below: false, at_home: self.is_local },
            Host::Address(address) => Server::Address(address.plain()),
        };
        let ports = self.port.map_or(Ports::Every, Ports::one);
        let (server, ports) = match (choice, self.is_local) {
            (Choice::No | Choice::This, _) => (one(), ports),
            (Choice::All, true) => (Server::Local, Ports::Every),
            (Choice::All, false) => (Server::Internet, Ports::Every),
        };
        Rule { allows: choice != Choice::No, about: About::Out(Reach { server, ports, protocol: None }) }
    }
}

/// The rule that the answer is when a program wants others to come to this port.
pub fn for_entrance(port: u16, protocol: Protocol, choice: Choice) -> Rule {
    let from = if choice == Choice::This { Scope::Local } else { Scope::Internet };
    Rule { allows: choice != Choice::No, about: About::In { ports: Ports::one(port), protocol: Some(protocol), from } }
}
