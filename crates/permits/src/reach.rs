//! Which servers a program may reach, and from where others may come to it: the rules of the firewall.
//!
//! The permission to use the network says that a program may do so at all. A rule says where:
//!
//! ```text
//! allow api.chat.com:443          allow *.chat.com:web           allow 203.0.113.7:25
//! block tracker.example           allow internet                 block internet
//! allow local                     allow 192.168.1.20:80          allow printer.example:631 local
//! allow in 5000 from local        allow in 5000-5010/udp from anywhere
//! ```
//!
//! * A server is a name, or an address. `*.` before a name with at least two parts stands for all names below it,
//!   and not for that name itself. `internet` is every public address, `local` everything else ([`Scope`]).
//! * Behind it can be a port, several (`8000-8010`), or `web`, which is 80 and 443, and then `/tcp` or `/udp`.
//!   Without them it is about all ports, and about both.
//! * `in` is the way in: a port here, and from where it can be reached.
//!
//! # Names that lead somewhere else
//!
//! Whoever owns `evil.example` can have it lead to the router at home. So a rule that allows a name allows it only
//! where that leads to the Internet. For a name in the own network the rule says `local` at its end, and then it is
//! about that alone. A rule that blocks a name blocks it wherever it leads.
//!
//! # Which rule holds
//!
//! The more precise one, and between two that are equally precise the one that blocks. An address or a
//! name with a port comes first, then one without, then `*.` (the longer one first), and `internet` and `local` at the end.
//! This is worked out for the user and for the administrators ([`judge`]) by themselves: a no of either
//! is a no, then a yes of either is a yes. If neither has said anything the user is asked.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::t;
use duffos_net::addr::name_ok;
pub use duffos_net::firewall::{Open, Protocol};
pub use duffos_net::scope::{Scope, Subnet, scope_of, scope_of_guest};
pub use duffos_net::{IpAddress, Ipv4, Ipv6};
use duffos_registry::value::{MAX_ITEM_BYTES, MAX_ITEMS};

use crate::asks::Word;
use crate::records::Stand;

mod asked;
mod holds;
mod names;
mod note;

pub use asked::{Asked, Choice, for_entrance};
pub use holds::Holds;
pub use names::Names;
pub use note::{BadReach, MOST_REACHES, Reaches, check_note};

/// So many rules a program can have: the registry has no longer lists.
pub const MOST_RULES: usize = MAX_ITEMS;
/// So many bytes they take together. All programs that the registry remembers have to fit into one file with
/// everything else of the user, or that is not read any more.
pub const MOST_BYTES: usize = 2048;

/// The words of the rules themselves. No server can be called like one of them: a yes to a computer
/// with the name `internet` would be one to all of the Internet.
const NOT_NAMES: [&str; 3] = [INTERNET, LOCAL, IN];
const INTERNET: &str = "internet";
const LOCAL: &str = "local";
const IN: &str = "in";
const FROM: &str = "from";
const ANYWHERE: &str = "anywhere";
const ALLOW: &str = "allow";
const BLOCK: &str = "block";
const WEB: &str = "web";
const BELOW: &str = "*.";
/// What stands for this computer itself, whatever a name server says about it.
const LOCALHOST: &str = "localhost";

/// The name of a server, in small letters and without the dot at the end that a name can have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name(String);

impl Name {
    /// Reads a name. `None` for what cannot be one: a name whose last part is a number is an address to some
    /// programs and none to others (`127.1`, `0x7f.1`, `1.2.3.4.`), and is refused.
    pub fn read(text: &str) -> Option<Name> {
        if !name_ok(text) {
            return None;
        }
        let name = text.strip_suffix('.').unwrap_or(text).to_ascii_lowercase();
        let last = name.rsplit('.').next().unwrap_or_default();
        let is_number = last.bytes().all(|byte| byte.is_ascii_digit())
            || last.strip_prefix("0x").is_some_and(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let is_none = is_number || last == LOCALHOST || NOT_NAMES.contains(&name.as_str());
        (!is_none).then_some(Name(name))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this name is one below `other`.
    fn is_below(&self, other: &Name) -> bool {
        self.0.strip_suffix(other.as_str()).is_some_and(|front| front.ends_with('.'))
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a program says where it wants to go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Host {
    Name(Name),
    Address(IpAddress),
}

impl Host {
    /// Reads what a program asks for the addresses of. Nobody has to be asked for those of an address, nor for that
    /// of `localhost`, which is always this computer. `None` for what is neither an address nor a name.
    pub fn read(text: &str) -> Option<Host> {
        if let Some(address) = IpAddress::parse(text) {
            return Some(Host::Address(address));
        }
        let last = text.strip_suffix('.').unwrap_or(text).rsplit('.').next().unwrap_or_default();
        if name_ok(text) && last.eq_ignore_ascii_case(LOCALHOST) {
            return Some(Host::Address(Ipv4::new(127, 0, 0, 1).into()));
        }
        Name::read(text).map(Host::Name)
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Host::Name(name) => write!(f, "{name}"),
            Host::Address(address) => write!(f, "{address}"),
        }
    }
}

/// What a rule is about: one server, or many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Server {
    /// The one with this name, or all below it. If `at_home`, as far as the name leads to a device in the own network.
    Named { name: Name, below: bool, at_home: bool },
    Address(IpAddress),
    Internet,
    Local,
}

/// The ports of a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ports {
    Every,
    /// 80 and 443.
    Web,
    /// From the first to the last. The first is not 0.
    Range(u16, u16),
}

impl Ports {
    pub const fn one(port: u16) -> Self {
        Ports::Range(port, port)
    }

    pub fn has(self, port: u16) -> bool {
        match self {
            Ports::Every => true,
            Ports::Web => port == 80 || port == 443,
            Ports::Range(first, last) => (first..=last).contains(&port),
        }
    }

    /// All of these but this one, in rows.
    fn without(self, port: u16) -> impl Iterator<Item = Ports> {
        let rows = match self {
            Ports::Every => [Some((1, u16::MAX)), None],
            Ports::Web => [Some((80, 80)), Some((443, 443))],
            Ports::Range(first, last) => [Some((first, last)), None],
        };
        let around = move |(first, last): (u16, u16)| {
            let below = port.checked_sub(1).map(|end| (first, last.min(end)));
            let above = port.checked_add(1).map(|begin| (first.max(begin), last));
            [below, above]
        };
        let is_row = |(first, last): &(u16, u16)| first <= last;
        rows.into_iter().flatten().flat_map(around).flatten().filter(is_row).map(|(first, last)| Ports::Range(first, last))
    }

    /// Whether all of `other` are among these.
    fn covers(self, other: Ports) -> bool {
        match other {
            Ports::Every => self == Ports::Every,
            Ports::Web => self.has(80) && self.has(443),
            Ports::Range(first, last) if first == last => self.has(first),
            Ports::Range(first, last) => match self {
                Ports::Every => true,
                Ports::Web => false,
                Ports::Range(from, to) => from <= first && last <= to,
            },
        }
    }

    /// Whether one port is among both. If there is one, it is the first of a row on one of the two sides.
    fn meets(self, other: Ports) -> bool {
        let has_first_of = |all: Ports, ports: Ports| match ports {
            Ports::Every => true,
            Ports::Web => all.has(80) || all.has(443),
            Ports::Range(first, _) => all.has(first),
        };
        has_first_of(self, other) || has_first_of(other, self)
    }

    /// Where something else begins to hold: the first port of each row, and the one behind it.
    fn edges(self) -> [Option<u16>; 4] {
        match self {
            Ports::Every => [None; 4],
            Ports::Web => [Some(80), Some(81), Some(443), Some(444)],
            Ports::Range(first, last) => [Some(first), last.checked_add(1), None, None],
        }
    }

    fn read(text: &str) -> Option<Ports> {
        let port = |text: &str| {
            let is_plain = text.bytes().all(|byte| byte.is_ascii_digit()) && !text.starts_with('0');
            text.parse().ok().filter(|_| is_plain)
        };
        if text == WEB {
            return Some(Ports::Web);
        }
        let (first, last) = match text.split_once('-') {
            Some((first, last)) => (port(first)?, port(last)?),
            None => (port(text)?, port(text)?),
        };
        match (first, last) {
            // As good as nothing said, and it is to win against no other rule.
            (1, u16::MAX) => Some(Ports::Every),
            _ => (first <= last).then_some(Ports::Range(first, last)),
        }
    }
}

impl fmt::Display for Ports {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ports::Every => Ok(()),
            Ports::Web => f.write_str(WEB),
            Ports::Range(first, last) if first == last => write!(f, "{first}"),
            Ports::Range(first, last) => write!(f, "{first}-{last}"),
        }
    }
}

/// Reads and writes what stands behind the ports.
fn protocol_of(text: &str) -> Option<(&str, Option<Protocol>)> {
    match text.split_once('/') {
        None => Some((text, None)),
        Some((front, "tcp")) => Some((front, Some(Protocol::Tcp))),
        Some((front, "udp")) => Some((front, Some(Protocol::Udp))),
        Some(_) => None,
    }
}

fn write_protocol(f: &mut fmt::Formatter<'_>, protocol: Option<Protocol>) -> fmt::Result {
    f.write_str(match protocol {
        None => "",
        Some(Protocol::Tcp) => "/tcp",
        Some(Protocol::Udp) => "/udp",
    })
}

/// Where to, at which ports, and how. Without a protocol it is both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    pub server: Server,
    pub ports: Ports,
    pub protocol: Option<Protocol>,
}

impl Reach {
    /// Reads a server with what stands behind it, up to the word about the own network.
    fn read(text: &str) -> Option<Reach> {
        let (text, protocol) = protocol_of(text)?;
        let (server, ports) = if let Some(rest) = text.strip_prefix('[') {
            // An address of sixteen bytes has colons itself.
            let (address, ports) = rest.split_once(']')?;
            let ports = if ports.is_empty() { None } else { Some(ports.strip_prefix(':')?) };
            address.contains(':').then_some(())?;
            (Server::Address(IpAddress::parse(address)?), ports)
        } else if text.matches(':').count() > 1 {
            (Server::Address(IpAddress::parse(text)?), None)
        } else {
            let (server, ports) = text.split_once(':').map_or((text, None), |(server, ports)| (server, Some(ports)));
            (Server::read(server)?, ports)
        };
        Some(Reach { server, ports: ports.map_or(Some(Ports::Every), Ports::read)?, protocol })
    }

    /// Whether everything that `other` is about is a part of this.
    fn covers(&self, other: &Reach) -> bool {
        self.server.covers(&other.server) && self.ports.covers(other.ports) && (self.protocol.is_none() || self.protocol == other.protocol)
    }

    /// Whether this is about a part of what `other` is about, and less precise: with a rule about `other` it would not
    /// hold any more for that part.
    fn gives_way_to(&self, other: &Reach) -> bool {
        let meets = self.ports.meets(other.ports) && (self.protocol.is_none() || other.protocol.is_none() || self.protocol == other.protocol);
        meets && self.server != other.server && self.server.covers(&other.server)
    }
}

impl Server {
    /// Whether everything that `other` stands for is among what this one does.
    fn covers(&self, other: &Server) -> bool {
        match (self, other) {
            (Server::Internet, Server::Address(address)) => scope_of(*address, &[]) == Scope::Internet,
            (Server::Local, Server::Address(address)) => scope_of(*address, &[]) == Scope::Local,
            (Server::Internet, Server::Named { at_home, .. }) => !at_home,
            (Server::Local, Server::Named { at_home, .. }) => *at_home,
            (Server::Named { name, below: true, at_home }, Server::Named { name: other, below, at_home: other_at_home }) => {
                at_home == other_at_home && (other.is_below(name) || *below && other == name)
            }
            (own, other) => own == other,
        }
    }

    fn read(text: &str) -> Option<Server> {
        match text {
            INTERNET => return Some(Server::Internet),
            LOCAL => return Some(Server::Local),
            _ => {}
        }
        if let Some(name) = text.strip_prefix(BELOW) {
            let name = Name::read(name).filter(|name| name.as_str().contains('.'))?;
            return Some(Server::Named { name, below: true, at_home: false });
        }
        Some(match Host::read(text)? {
            Host::Name(name) => Server::Named { name, below: false, at_home: false },
            Host::Address(address) => Server::Address(address),
        })
    }
}

/// Without the word about the own network, which stands at the end of the rule.
impl fmt::Display for Reach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.server {
            Server::Named { name, below, .. } => write!(f, "{}{name}", if *below { BELOW } else { "" })?,
            Server::Address(address @ IpAddress::V6(_)) => write!(f, "[{address}]")?,
            Server::Address(address) => write!(f, "{address}")?,
            Server::Internet => f.write_str(INTERNET)?,
            Server::Local => f.write_str(LOCAL)?,
        }
        if self.ports != Ports::Every {
            write!(f, ":{}", self.ports)?;
        }
        write_protocol(f, self.protocol)
    }
}

/// Which way a rule is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    Out(Reach),
    /// Others who come to a port here: devices in the own network, or anybody. A public network lets nobody in all the
    /// same.
    In { ports: Ports, protocol: Option<Protocol>, from: Scope },
}

/// One rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub allows: bool,
    pub about: About,
}

impl Rule {
    /// Reads a rule. `None` for a text that is none: nothing is guessed.
    pub fn read(text: &str) -> Option<Rule> {
        let mut words = text.split_whitespace();
        let allows = match words.next()? {
            ALLOW => true,
            BLOCK => false,
            _ => return None,
        };
        let about = match (words.next()?, words.next(), words.next(), words.next()) {
            (IN, Some(FROM), Some(from), None) => About::In { ports: Ports::Every, protocol: None, from: from_where(from)? },
            (IN, Some(ports), Some(FROM), Some(from)) => {
                let (ports, protocol) = protocol_of(ports)?;
                About::In { ports: Ports::read(ports)?, protocol, from: from_where(from)? }
            }
            (IN, ..) => return None,
            (server, None, ..) => About::Out(Reach::read(server)?),
            (server, Some(LOCAL), None, None) => {
                let mut reach = Reach::read(server)?;
                let Server::Named { at_home, .. } = &mut reach.server else {
                    return None;
                };
                *at_home = true;
                About::Out(reach)
            }
            _ => return None,
        };
        words.next().is_none().then_some(Rule { allows, about })
    }
}

impl Rule {
    /// Reads what the user types where a server is asked for: one as it stands in a rule. An address of a page is one as
    /// well, as far as it says which server that is. Who may come in is not said there, and so `None` for that.
    pub fn typed(text: &str, allows: bool) -> Option<Rule> {
        let text = text.trim();
        let server = match text.split_once("://") {
            Some((_, page)) => page.split(['/', '?', '#']).next().unwrap_or(page),
            None => text,
        };
        let rule = Rule::read(&format!("{} {}", if allows { ALLOW } else { BLOCK }, server.to_ascii_lowercase()))?;
        matches!(rule.about, About::Out(_)).then_some(rule)
    }

    /// The permission that a yes is of no use without. What blocks something needs none, and gives none.
    pub fn needs(&self) -> Option<Word> {
        self.allows.then_some(match self.about {
            About::Out(_) => Word::Network,
            About::In { .. } => Word::NetworkListen,
        })
    }
}

fn from_where(text: &str) -> Option<Scope> {
    match text {
        LOCAL => Some(Scope::Local),
        ANYWHERE => Some(Scope::Internet),
        _ => None,
    }
}

/// The text [`Rule::read`] reads.
impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ", if self.allows { ALLOW } else { BLOCK })?;
        match &self.about {
            About::Out(reach) => {
                let is_at_home = matches!(reach.server, Server::Named { at_home: true, .. });
                write!(f, "{reach}{}", if is_at_home { " local" } else { "" })
            }
            About::In { ports, protocol, from } => {
                f.write_str(IN)?;
                match (ports, protocol) {
                    (Ports::Every, None) => {}
                    // Without the ports the protocol would have no place, and the rule would be about both.
                    (Ports::Every, Some(_)) => write!(f, " 1-{}", u16::MAX)?,
                    _ => write!(f, " {ports}")?,
                }
                write_protocol(f, *protocol)?;
                write!(f, " {FROM} {}", if *from == Scope::Local { LOCAL } else { ANYWHERE })
            }
        }
    }
}

/// There is no room for one more rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRoom;

/// What one of the two, the user or an administrator, has said about a program and the network.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules(Vec<Rule>);

impl Rules {
    /// Reads the list that the registry has. `unread` is told of each line that is no rule: it is left out.
    pub fn read<'a>(lines: impl IntoIterator<Item = &'a str>, mut unread: impl FnMut(&str)) -> Rules {
        let mut rules = Vec::new();
        for line in lines {
            match Rule::read(line) {
                Some(rule) => rules.push(rule),
                None => unread(line),
            }
        }
        Rules(rules)
    }

    pub fn all(&self) -> &[Rule] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The list for the registry.
    pub fn lines(&self) -> Vec<String> {
        self.0.iter().map(Rule::to_string).collect()
    }

    /// Says something from now on. What was said about just the same goes, and this stands in its place: whoever looks at
    /// the list finds it where it was. An error if there is no room, and then everything is as before.
    pub fn say(&mut self, rule: Rule) -> Result<(), NoRoom> {
        if let Some(place) = self.0.iter().position(|known| known.about == rule.about) {
            self.forget(&rule.about);
            self.0.insert(place, rule);
            return Ok(());
        }
        let length = |rule: &Rule| rule.to_string().len();
        // Between two of them the registry writes a comma and a blank.
        let all: usize = self.0.iter().map(|rule| length(rule) + 2).sum();
        let is_room = self.0.len() < MOST_RULES && length(&rule) <= MAX_ITEM_BYTES && all + length(&rule) <= MOST_BYTES;
        is_room.then(|| self.0.push(rule)).ok_or(NoRoom)
    }

    /// Says something that holds until the program ends. It is written down nowhere, so there is room for it however long
    /// the name in it is. Of more than [`MOST_RULES`] the first one that allows something goes, and the user is
    /// asked about that again.
    pub fn say_for_now(&mut self, rule: Rule) {
        self.forget(&rule.about);
        if self.0.len() >= MOST_RULES {
            let first = self.0.iter().position(|rule| rule.allows).unwrap_or(0);
            self.0.remove(first);
        }
        self.0.push(rule);
    }

    /// Allows just what was `asked`, whatever these rules have said about that until now. What they have said about anything
    /// else goes on to hold. An error if there is no room, and then everything is as before.
    pub fn allow(&mut self, asked: &Asked) -> Result<(), NoRoom> {
        let scope = if asked.is_local { Scope::Local } else { Scope::Internet };
        let place = match &asked.host {
            Host::Name(name) => Place { name: Some(name), address: asked.address.map(|address| (address.plain(), scope)) },
            Host::Address(address) => Place { name: None, address: Some((address.plain(), scope)) },
        };
        // Of two that are equally precise the one that blocks counts: with this rule for the name there may be one for the
        // address, or for some ports more. All others are less precise.
        self.let_through(asked.rule(Choice::This), |rule| {
            let About::Out(reach) = &rule.about else {
                return None;
            };
            place.precision(&reach.server, false).filter(|precision| *precision == Place::ONE)?;
            let but_this = |ports| Rule { allows: false, about: About::Out(Reach { ports, ..reach.clone() }) };
            match asked.port {
                Some(port) => (reach.ports != Ports::Every && reach.ports.has(port)).then(|| reach.ports.without(port).map(but_this).collect()),
                None => (reach.ports == Ports::Every).then(Vec::new),
            }
        })
    }

    /// The same for those who come to this port.
    pub fn allow_entrance(&mut self, port: u16, protocol: Protocol, choice: Choice) -> Result<(), NoRoom> {
        self.let_through(for_entrance(port, protocol, choice), |rule| {
            let About::In { ports, protocol: only, from } = rule.about else {
                return None;
            };
            let is_as_precise = ports != Ports::Every && ports.has(port) && only.is_none_or(|only| only == protocol);
            if !is_as_precise || from == Scope::Internet && choice == Choice::This {
                return None;
            }
            let block = |ports, protocol| Rule { allows: false, about: About::In { ports, protocol, from } };
            let other = if protocol == Protocol::Tcp { Protocol::Udp } else { Protocol::Tcp };
            // The same port, if it was about both kinds.
            let of_the_other = only.is_none().then(|| block(Ports::one(port), Some(other)));
            Some(ports.without(port).map(|ports| block(ports, only)).chain(of_the_other).collect())
        })
    }

    /// Says `yes`, and has what stands against it make way: `what_is_left` says of a rule that blocks something what goes
    /// on to hold of it. `None` for one that does not stand against it.
    fn let_through(&mut self, yes: Rule, what_is_left: impl Fn(&Rule) -> Option<Vec<Rule>>) -> Result<(), NoRoom> {
        let (mut rules, mut left, mut is_said) = (Rules::default(), Vec::new(), false);
        for rule in &self.0 {
            if rule.about == yes.about {
                // What was said about just the same until now: the yes stands in its place.
                if !is_said {
                    rules.0.push(yes.clone());
                }
                is_said = true;
                continue;
            }
            match Some(rule).filter(|rule| !rule.allows).and_then(&what_is_left) {
                Some(rest) => left.extend(rest),
                None => rules.0.push(rule.clone()),
            }
        }
        if !is_said {
            rules.say(yes)?;
        }
        left.into_iter().try_for_each(|rule| rules.say(rule))?;
        *self = rules;
        Ok(())
    }

    /// Turns the switch `on` or off that is about just this, beside what somebody else says (`besides`). Taking back
    /// what was said is enough where that comes to the same. `unsaid` is what the switch shows as long as nobody has said
    /// anything, if that is enough: a program is asked about again then, and one that comes with the system may.
    pub fn turn(&mut self, besides: &Rules, about: &About, on: bool, unsaid: Option<bool>) -> Result<(), NoRoom> {
        let mut without = self.clone();
        without.forget(about);
        let is_right = match stand_of(&without, besides, about) {
            Stand::Open => unsaid == Some(on),
            stand => (stand == Stand::Yes) == on,
        };
        if !is_right {
            return self.say(Rule { allows: on, about: about.clone() });
        }
        *self = without;
        Ok(())
    }

    /// Takes back what was said about this.
    pub fn forget(&mut self, about: &About) {
        self.0.retain(|rule| rule.about != *about);
    }

    /// What is said about just this, whatever else holds.
    pub fn about(&self, about: &About) -> Option<bool> {
        let mut said = self.0.iter().filter(|rule| rule.about == *about).map(|rule| rule.allows).peekable();
        said.peek()?;
        Some(said.all(|allows| allows))
    }

    /// What two of these come to, where both are of the same user: that of the program that was there before, and that
    /// of the one in its place. If there is no room for all of it, what blocks comes first.
    pub(crate) fn with(&self, other: &Rules) -> Rules {
        let mut both = Rules::default();
        for allows in [false, true] {
            for rule in self.0.iter().chain(&other.0).filter(|rule| rule.allows == allows) {
                if both.about(&rule.about) != Some(false) {
                    let _ = both.say(rule.clone());
                }
            }
        }
        both
    }

    /// The rules that block, alone.
    pub(crate) fn only_blocked(&self) -> Rules {
        Rules(self.0.iter().filter(|rule| !rule.allows).cloned().collect())
    }

    /// Whether there is nothing new in a yes to `reach`: one of these is about all of it, or refuses a part of it that a yes
    /// to so precise a thing would open.
    fn settle(&self, reach: &Reach) -> bool {
        self.0.iter().any(|rule| matches!(&rule.about, About::Out(own) if own.covers(reach) || !rule.allows && own.gives_way_to(reach)))
    }

    /// The most precise rule about this, and those that are as precise.
    fn decide(&self, place: &Place<'_>, port: u16, protocol: Protocol) -> Said {
        let mut best = None;
        for rule in &self.0 {
            let About::Out(reach) = &rule.about else {
                continue;
            };
            if !reach.ports.has(port) || reach.protocol.is_some_and(|only| only != protocol) {
                continue;
            }
            let Some((kind, length)) = place.precision(&reach.server, rule.allows) else {
                continue;
            };
            best = heavier(best, (kind, length, reach.ports != Ports::Every), rule.allows);
        }
        Said::of(best)
    }

    /// The same for somebody who comes from there to a port here.
    fn decide_entrance(&self, port: u16, protocol: Protocol, scope: Scope) -> Said {
        let mut best = None;
        for rule in &self.0 {
            let About::In { ports, protocol: only, from } = rule.about else {
                continue;
            };
            // From anywhere is from home as well.
            let is_about_him = from == Scope::Internet || scope == Scope::Local;
            if is_about_him && ports.has(port) && only.is_none_or(|only| only == protocol) {
                best = heavier(best, (ports != Ports::Every, from == Scope::Local), rule.allows);
            }
        }
        Said::of(best)
    }
}

/// How the switch stands that is about just this, of which the user and the administrators can have said something.
pub fn stand_of(own: &Rules, common: &Rules, about: &About) -> Stand {
    match (own.about(about), common.about(about)) {
        (_, Some(false)) => Stand::NoForAll,
        (Some(false), _) => Stand::No,
        (None, None) => Stand::Open,
        _ => Stand::Yes,
    }
}

/// The heavier one of the best rule so far and another one. Of two that weigh the same the one that blocks counts.
fn heavier<W: Ord>(best: Option<(W, bool)>, weight: W, allows: bool) -> Option<(W, bool)> {
    Some(match best {
        Some((most, before)) if most > weight => (most, before),
        Some((most, before)) if most == weight => (most, before && allows),
        _ => (weight, allows),
    })
}

/// What the rules say to something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Yes,
    No,
    /// Nobody has said anything about it.
    Nothing,
}

impl Said {
    fn of<W>(best: Option<(W, bool)>) -> Said {
        match best {
            Some((_, true)) => Said::Yes,
            Some((_, false)) => Said::No,
            None => Said::Nothing,
        }
    }

    /// What two say who can both decide it: the user, and an administrator.
    pub fn or(self, other: Said) -> Said {
        match (self, other) {
            (Said::No, _) | (_, Said::No) => Said::No,
            (Said::Yes, _) | (_, Said::Yes) => Said::Yes,
            _ => Said::Nothing,
        }
    }

    /// What it comes to for a program and one that has started it: both have to be allowed it.
    pub fn and(self, starter: Said) -> Said {
        match (self, starter) {
            (Said::No, _) | (_, Said::No) => Said::No,
            (Said::Nothing, _) | (_, Said::Nothing) => Said::Nothing,
            _ => Said::Yes,
        }
    }
}

/// Where a program wants to go.
#[derive(Clone, Copy, Debug)]
pub enum Goal<'a> {
    /// The computer with this name. Where that leads nobody knows yet: whether the program may go there is
    /// judged before a name server is asked, since a question for a name tells somebody that name.
    Name(&'a Name),
    /// This address. `names` are those that the program was given it for. It may have none.
    Address { address: IpAddress, names: &'a [Name] },
}

/// What a program wants to do.
#[derive(Clone, Copy, Debug)]
pub struct Wish<'a> {
    pub goal: Goal<'a>,
    /// Nothing if the program has not said which one.
    pub port: Option<u16>,
    pub protocol: Option<Protocol>,
}

/// A place that a rule can be about: a name, an address, or a name that has led to an address.
struct Place<'a> {
    name: Option<&'a Name>,
    address: Option<(IpAddress, Scope)>,
}

impl Place<'_> {
    /// How precise a rule is that names the one server.
    const ONE: (u8, usize) = (3, 0);

    /// How precisely a rule with this server is about the place, if it is. The greater one is the more precise.
    fn precision(&self, server: &Server, allows: bool) -> Option<(u8, usize)> {
        const WIDE: (u8, usize) = (1, 0);
        let scope = self.address.map(|(_, scope)| scope);
        match server {
            // What is allowed is allowed at that address. What is forbidden is so under every other one that leads there.
            Server::Address(address) => {
                let is_it = |own: IpAddress| own == address.plain() || !allows && own.leads_to(*address);
                self.address.is_some_and(|(own, _)| is_it(own)).then_some(Self::ONE)
            }
            Server::Named { name, below, at_home } => {
                let leads_there = match (at_home, scope) {
                    // As long as nobody knows where it leads, one that is allowed at home can be asked for.
                    (true, None) => allows,
                    (true, Some(scope)) => scope == Scope::Local,
                    (false, Some(Scope::Local)) => !allows,
                    (false, _) => true,
                };
                let own = self.name.filter(|_| leads_there)?;
                match below {
                    true => own.is_below(name).then_some((2, name.as_str().len())),
                    false => (own == name).then_some(Self::ONE),
                }
            }
            // A name server is one of the Internet, whoever has it, and so is what is asked there.
            Server::Internet => (scope != Some(Scope::Local)).then_some(WIDE),
            Server::Local => (scope == Some(Scope::Local)).then_some(WIDE),
        }
    }
}

/// The two addresses that stand for "none". To some systems they are this computer.
const NOWHERE_V4: IpAddress = IpAddress::V4(Ipv4::UNSPECIFIED);
const NOWHERE_V6: IpAddress = IpAddress::V6(Ipv6::UNSPECIFIED);

/// What the rules of the user and those of the administrators say to what a program wants, on a computer in these
/// networks.
///
/// Where the port or the protocol is not known, it is a yes if there is one that the program may, and a no if
/// it may none. An address that belongs to several names is judged for each of them, and a no to one is a no.
pub fn judge(own: &Rules, common: &Rules, wish: Wish<'_>, networks: &[Subnet]) -> Said {
    // There is no such port, and no such machine.
    let is_nowhere = matches!(wish.goal, Goal::Address { address, .. } if [NOWHERE_V4, NOWHERE_V6].contains(&address.plain()));
    if wish.port == Some(0) || is_nowhere {
        return Said::No;
    }
    let judge = |place| judge_place([own, common], &place, wish);
    match wish.goal {
        Goal::Name(name) => judge(Place { name: Some(name), address: None }),
        Goal::Address { address, names } => {
            let address = Some((address.plain(), scope_of(address, networks)));
            match names {
                [] => judge(Place { name: None, address }),
                _ => names.iter().map(|name| judge(Place { name: Some(name), address })).fold(Said::Nothing, Said::or),
            }
        }
    }
}

fn judge_place(rules: [&Rules; 2], place: &Place<'_>, wish: Wish<'_>) -> Said {
    let at = |port, protocol| rules.map(|rules| rules.decide(place, port, protocol)).into_iter().fold(Said::Nothing, Said::or);
    let is_about_it = |rule: &&Rule| matches!(&rule.about, About::Out(reach) if place.precision(&reach.server, rule.allows).is_some());
    // Between two edges every port is like the first one.
    let edges = rules.into_iter().flat_map(|rules| &rules.0).filter(is_about_it).flat_map(|rule| match &rule.about {
        About::Out(reach) => reach.ports.edges(),
        About::In { .. } => Ports::Every.edges(),
    });
    let ports = core::iter::once(wish.port.unwrap_or(1)).chain(edges.flatten().take_while(|_| wish.port.is_none()));
    let mut is_no = true;
    for port in ports {
        for protocol in [Protocol::Tcp, Protocol::Udp] {
            if wish.protocol.is_some_and(|only| only != protocol) {
                continue;
            }
            match at(port, protocol) {
                Said::Yes => return Said::Yes,
                Said::Nothing => is_no = false,
                Said::No => {}
            }
        }
    }
    if is_no { Said::No } else { Said::Nothing }
}

/// Who may come to a port of a program, by the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entrance {
    /// Whoever is in the own network.
    pub local: Said,
    /// Anybody else.
    pub internet: Said,
}

impl Entrance {
    /// What two say who can both decide it: for one, what holds until the program ends and what is written down.
    pub fn or(self, other: Entrance) -> Entrance {
        Entrance { local: self.local.or(other.local), internet: self.internet.or(other.internet) }
    }

    /// What it comes to for a program and one that has started it.
    pub fn and(self, starter: Entrance) -> Entrance {
        Entrance { local: self.local.and(starter.local), internet: self.internet.and(starter.internet) }
    }

    /// Whether the user is still to be asked: nobody has said anything about those at home, and nobody else is
    /// let in. Where the home is refused he is not. Each yes would be one to the home as well, and if it was an administrator
    /// who has refused that, "only from my home network" would change nothing, and he would be asked again and again.
    pub fn is_unsaid(self) -> bool {
        self.local == Said::Nothing && self.internet != Said::Yes
    }

    /// For whom the port is open, as the judge of the frames wants to know it.
    pub fn open(self) -> Open {
        Open { local: self.local == Said::Yes, internet: self.internet == Said::Yes }
    }
}

/// Who may come to this port of a program, by the rules of the user and those of the administrators. The more precise
/// rule is the one with a port, and then the one about the own network.
pub fn judge_entrance(own: &Rules, common: &Rules, port: u16, protocol: Protocol) -> Entrance {
    let from = |scope| own.decide_entrance(port, protocol, scope).or(common.decide_entrance(port, protocol, scope));
    Entrance { local: from(Scope::Local), internet: from(Scope::Internet) }
}

/// What a port is commonly for, as it stands in brackets behind its number. To be translated where it is shown.
/// Nobody has to keep to it.
pub fn use_of(port: u16) -> Option<&'static str> {
    Some(match port {
        21 => t!("sending files"),
        22 => t!("remote control, encrypted"),
        23 => t!("remote control"),
        25 | 587 => t!("sending mail"),
        465 => t!("sending mail, encrypted"),
        53 => t!("asking for names"),
        853 => t!("asking for names, encrypted"),
        80 | 8080 => t!("web"),
        443 | 8443 => t!("web, encrypted"),
        110 | 143 => t!("receiving mail"),
        993 | 995 => t!("receiving mail, encrypted"),
        123 => t!("asking for the time"),
        139 | 445 => t!("shared folders"),
        515 | 631 | 9100 => t!("printing"),
        1900 | 5353 => t!("looking for devices"),
        3389 | 5900 => t!("the screen of another computer"),
        _ => return None,
    })
}

/// A port with what it is commonly for: "443 (web, encrypted)".
pub fn port_shown(port: u16) -> String {
    match use_of(port) {
        Some(what) => format!("{port} ({})", duffos_lang::tr(what)),
        None => port.to_string(),
    }
}

#[cfg(test)]
mod tests;
