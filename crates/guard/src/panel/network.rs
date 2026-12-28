//! The questions of the firewall: where a program may connect to, who may connect to it, and whether a network is
//! one at home.
//!
//! The name of a server is on one line. If it is too long for that, something is left out of its middle and never
//! of its end, for the end says whose server it is: `api.chat.com.evil.example` is none of `chat.com`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_gfx::icons::Icon;
use duffos_lang::{tf, tr};

use super::arrange::{GAP, MAX_NAME, PICTURE, Rows, tidy, where_from};
use super::{Button, Tone};
use crate::reach::{Asked, Host, Protocol, Reaches, port_shown};

/// So many servers stand on the panel when a program asks for its permissions. More of them nobody reads, and a yes is
/// for no server that is not there.
pub const MOST_SERVERS: usize = 6;

/// The program that the user is asked about, and that his answer is kept for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    pub program: String,
    pub icon: Icon,
    /// Where it was started from, as it is shown.
    pub file: String,
    /// Who has signed the package it was installed from, as it follows "signed by"; nothing if nobody has.
    pub maker: Option<String>,
    /// Another program that has to do with it, if there is one.
    pub other: Option<Other>,
}

/// One of two programs that both have to be allowed something, by its name. The answer is about the other one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Other {
    /// This one has started the program the answer is about, and may do it already.
    Starter(String),
    /// This one wants to do it, and was started by the program the answer is about.
    Started(String),
}

impl Asking {
    /// Who wants something: "Chat", or "curl, started by Chat,".
    fn names(&self) -> String {
        let own = tidy(&self.program, MAX_NAME);
        let (program, starter) = match &self.other {
            None => return own,
            Some(Other::Starter(starter)) => (own, tidy(starter, MAX_NAME)),
            Some(Other::Started(program)) => (tidy(program, MAX_NAME), own),
        };
        tf!("{program}, started by {starter},", program = program, starter = starter)
    }

    /// Where the program is from. Of two of them it says whose answer it will be.
    fn about(&self) -> String {
        let from = where_from(&self.file, self.maker.as_deref(), false);
        match self.other {
            None => from,
            Some(_) => tf!("The answer is for {program}.", program = tidy(&self.program, MAX_NAME)) + " " + &from,
        }
    }
}

/// For the line that a test build writes.
impl fmt::Display for Asking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.other {
            None => write!(f, "{}", self.program),
            Some(Other::Starter(starter)) => write!(f, "{} started by {starter}", self.program),
            Some(Other::Started(program)) => write!(f, "{program} started by {}", self.program),
        }
    }
}

/// Where a program wants to go, in the same line.
pub(super) fn place(to: &Asked) -> String {
    let port = to.port.map_or(String::from("any port"), |port| format!("port {port}"));
    let address = to.address.map_or(String::new(), |address| format!(" = {address}"));
    format!("{}{address}, {port}{}", to.host, if to.is_local { ", at home" } else { "" })
}

pub(super) fn name_of(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Tcp => "TCP",
        Protocol::Udp => "UDP",
    }
}

/// Whether what is sent there reaches more than one machine.
fn is_for_many(to: &Asked) -> bool {
    matches!(to.host, Host::Address(address) if address.is_for_many())
}

/// The button that allows what was asked, and nothing else.
pub(super) fn this(to: &Asked) -> Button {
    match to.is_local {
        false => Button::ThisServer,
        true if is_for_many(to) => Button::ThisAddress,
        true => Button::ThisDevice,
    }
}

/// The words beside the box.
pub(super) fn until_it_ends() -> &'static str {
    tr("Only until it ends")
}

impl Rows {
    pub(super) fn server(&mut self, by: &Asking, to: &Asked) {
        let indent = PICTURE + GAP;
        self.heading(by.icon, &tf!("{program} wants to connect to", program = by.names()), &[]);
        self.y += GAP / 2;
        self.text(&tidy(&format!("{}", to.host), self.columns(indent)), Tone::Heading, indent);
        let port = match to.port {
            Some(port) => tf!("Port {port}", port = port_shown(port)),
            None => String::from(tr("The program has not said which port. The answer holds for all.")),
        };
        self.text(&port, Tone::Plain, indent);
        let place = match (&to.host, to.address, to.is_local) {
            _ if is_for_many(to) => Some(String::from(tr("All devices in your own network hear what is sent there."))),
            (Host::Address(_), _, true) => Some(String::from(tr("This is a device in your own network."))),
            (Host::Address(_), _, false) => Some(String::from(tr("This is an address. The program has not said the name of the server."))),
            (Host::Name(_), Some(address), true) => {
                Some(tf!("This name leads to a device in your own network: {address}.", address = address))
            }
            (Host::Name(_), None, true) => Some(String::from(tr("This name leads to a device in your own network."))),
            (Host::Name(_), _, false) => None,
        };
        if let Some(place) = place {
            self.text(&place, Tone::Plain, indent);
        }
        self.about_and_answers(by, [this(to), if to.is_local { Button::AllDevices } else { Button::AllServers }]);
    }

    pub(super) fn entrance(&mut self, by: &Asking, port: u16, protocol: Protocol) {
        let indent = PICTURE + GAP;
        self.heading(by.icon, &tf!("{program} wants to let others connect to it", program = by.names()), &[]);
        self.y += GAP / 2;
        let port = tf!("Port {port}", port = port_shown(port));
        self.text(&format!("{port}, {}", name_of(protocol)), Tone::Plain, indent);
        self.text(tr("In a public network nobody can, whatever you answer."), Tone::Plain, indent);
        self.about_and_answers(by, [Button::FromHome, Button::FromAnywhere]);
    }

    /// What is below both of these.
    fn about_and_answers(&mut self, by: &Asking, [this, all]: [Button; 2]) {
        self.gap();
        self.text(&by.about(), Tone::Muted, 0);
        self.gap();
        self.tick();
        self.y += 2 * GAP;
        self.buttons(&[this, all, Button::No]);
    }

    pub(super) fn network(&mut self, network: &str) {
        let addresses = tf!("Addresses: {network}", network = tidy(network, MAX_NAME));
        self.heading(Icon::Network, tr("Is this network at home?"), &[(&addresses, Tone::Plain)]);
        self.gap();
        let at_home = tr("At home, other devices can reach the programs that you have opened to them. In a public network, such as that of a hotel, nobody can connect to this computer.");
        self.text(at_home, Tone::Muted, 0);
        self.y += 2 * GAP;
        self.buttons(&[Button::AtHome, Button::Public]);
    }

    /// The servers of a program's note, below its wish to use the network. If there is little room (`short`), each of
    /// them has half a line.
    pub(super) fn servers(&mut self, servers: &Reaches, short: bool) {
        let indent = PICTURE + GAP;
        // One of them never takes more than a line, so that they all have their place.
        let most = self.columns(indent) / if short { 2 } else { 1 } - 1;
        let names: Vec<String> = servers.shown().take(MOST_SERVERS).map(|server| tidy(&server, most)).collect();
        self.text(&tf!("and to connect to {servers}", servers = names.join(", ")), Tone::Muted, indent);
    }
}
