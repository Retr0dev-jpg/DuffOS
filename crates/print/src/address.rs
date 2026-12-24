//! Where a printer on the network is.
//!
//! ```
//! use duffos_print::address::Address;
//!
//! let printer = Address::parse("ipp://printer.lab/ipp/print").unwrap();
//! assert_eq!(printer.to_string(), "ipp://printer.lab/ipp/print");
//! // Most people know no more than where it is. Then there is more than one way to try.
//! let ways = Address::guess("192.168.1.20").unwrap();
//! assert_eq!(ways[0].to_string(), "ipp://192.168.1.20/ipp/print");
//! assert_eq!(ways.last().unwrap().to_string(), "socket://192.168.1.20:9100");
//! ```

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Say, Speaker, Word, say, t};
use duffos_net::http::{Scheme, Url, UrlError};

use crate::ipp;

/// The port of a printer that prints whatever comes.
pub const RAW_PORT: u16 = 9100;
/// Where nearly every printer listens to IPP, and where those do that are older than this
/// habit.
const PATHS: [&str; 2] = ["/ipp/print", "/"];
/// Longer than this is no address of a printer.
const LONGEST: usize = 500;

/// Where a printer is, and how it is spoken to there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    /// With IPP. The requests go to this address over HTTP.
    Ipp(Url),
    /// With nothing: what goes to this port is printed.
    Raw { host: String, port: u16 },
}

/// Why a text is no address of a printer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressError {
    /// It names another way than those there are here (`lpd://`).
    Way,
    /// It names nothing that could be a printer.
    Host,
    /// What it names is not where it could be: a port, a sign.
    Url(UrlError),
    /// It is longer than any address.
    Long,
}

impl From<UrlError> for AddressError {
    fn from(error: UrlError) -> Self {
        match error {
            UrlError::Host => AddressError::Host,
            UrlError::Scheme => AddressError::Way,
            other => AddressError::Url(other),
        }
    }
}

impl Say for AddressError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        Word(match self {
            AddressError::Way => t!("the address of a printer begins with ipp://, ipps:// or socket://, or with nothing of the kind"),
            AddressError::Host => t!("the address names no printer"),
            AddressError::Url(error) => error.message(),
            AddressError::Long => t!("the address is too long"),
        })
        .say(to)
    }
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// An address behind `://`. The port is the one of IPP where none is named, whether it is
/// encrypted or not.
fn ipp(scheme: Scheme, rest: &str) -> Result<Address, AddressError> {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let names_a_port = rest[..end].rsplit_once(':').is_some_and(|(_, behind)| !behind.contains(']'));
    let mut url = Url::parse(&alloc::format!("{}://{rest}", scheme.name()))?;
    if !names_a_port {
        url.port = ipp::PORT;
    }
    Ok(Address::Ipp(url))
}

fn raw(rest: &str) -> Result<Address, AddressError> {
    let url = Url::parse(&alloc::format!("http://{rest}"))?;
    if url.path != "/" {
        return Err(AddressError::Host);
    }
    let port = if rest.trim_end_matches('/').rsplit_once(':').is_some_and(|(_, behind)| !behind.contains(']')) {
        url.port
    } else {
        RAW_PORT
    };
    Ok(Address::Raw { host: url.host, port })
}

impl Address {
    /// Reads an address that says how the printer is spoken to, as the registry has them.
    pub fn parse(text: &str) -> Result<Address, AddressError> {
        if text.len() > LONGEST {
            return Err(AddressError::Long);
        }
        let (way, rest) = text.split_once("://").ok_or(AddressError::Way)?;
        match () {
            _ if way.eq_ignore_ascii_case("ipp") => ipp(Scheme::Http, rest),
            _ if way.eq_ignore_ascii_case("ipps") => ipp(Scheme::Https, rest),
            _ if way.eq_ignore_ascii_case("socket") => raw(rest),
            _ => Err(AddressError::Way),
        }
    }

    /// Reads what somebody has typed, who may know no more than the name or the number of
    /// the printer: the addresses at which it is to be looked for, one after the other.
    pub fn guess(text: &str) -> Result<Vec<Address>, AddressError> {
        let text = text.trim();
        if text.len() > LONGEST {
            return Err(AddressError::Long);
        }
        if text.contains("://") {
            return Ok(vec![Self::parse(text)?]);
        }
        let named = ipp(Scheme::Http, text)?;
        let Address::Ipp(url) = &named else {
            return Ok(vec![named]);
        };
        if url.port == RAW_PORT {
            return Ok(vec![raw(text)?]);
        }
        if url.path != "/" {
            return Ok(vec![named]);
        }
        let mut ways: Vec<Address> = PATHS.iter().map(|path| Address::Ipp(Url { path: String::from(*path), ..url.clone() })).collect();
        if url.port == ipp::PORT {
            ways.push(Address::Raw { host: url.host.clone(), port: RAW_PORT });
        }
        Ok(ways)
    }

    /// The name or the number of the computer that the printer is.
    pub fn host(&self) -> &str {
        match self {
            Address::Ipp(url) => &url.host,
            Address::Raw { host, .. } => host,
        }
    }

    /// Whether nobody on the way can read what is sent there.
    pub fn is_secure(&self) -> bool {
        matches!(self, Address::Ipp(url) if url.scheme == Scheme::Https)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Address::Ipp(url) => {
                let way = if self.is_secure() { "ipps" } else { "ipp" };
                let port = if url.port == ipp::PORT { String::new() } else { alloc::format!(":{}", url.port) };
                write!(f, "{way}://{}{port}{}", url.host, url.path)
            }
            Address::Raw { host, port } => write!(f, "socket://{host}:{port}"),
        }
    }
}

/// The words for how a printer is connected, for people: "10.77.0.1, over IPP".
impl Say for Address {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        let host = duffos_lang::Plain(self.host().to_string());
        match self {
            Address::Ipp(_) if self.is_secure() => say!(to, "{host}, encrypted", host = host),
            Address::Ipp(_) => say!(to, "{host}, over IPP", host = host),
            Address::Raw { port, .. } => say!(to, "{host}, port {port}", host = host, port = duffos_lang::Plain(port)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::string::ToString;

    use super::*;

    fn guessed(text: &str) -> Vec<String> {
        Address::guess(text).unwrap().iter().map(ToString::to_string).collect()
    }

    #[test]
    fn what_the_registry_has_is_read_as_it_was_written() {
        for text in [
            "ipp://printer.lab/ipp/print",
            "ipp://10.77.0.1:8631/printers/office?x=1",
            "ipps://printer.lab/ipp/print",
            "ipps://printer.lab:443/ipp/print",
            "socket://10.77.0.9:9100",
            "socket://10.77.0.9:9101",
        ] {
            assert_eq!(Address::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(Address::parse("IPP://Printer.LAB").unwrap().to_string(), "ipp://printer.lab/");
        assert_eq!(Address::parse("socket://10.77.0.9/").unwrap().to_string(), "socket://10.77.0.9:9100");
    }

    #[test]
    fn requests_go_to_the_port_of_ipp() {
        let Address::Ipp(url) = Address::parse("ipps://printer.lab/ipp/print").unwrap() else { panic!() };
        assert_eq!((url.scheme, url.server().as_str()), (Scheme::Https, "printer.lab:631"));
        let Address::Ipp(url) = Address::parse("ipp://printer.lab:80/").unwrap() else { panic!() };
        assert_eq!(url.server(), "printer.lab");
    }

    #[test]
    fn whoever_knows_only_a_name_is_helped() {
        assert_eq!(guessed(" 10.77.0.1 "), ["ipp://10.77.0.1/ipp/print", "ipp://10.77.0.1/", "socket://10.77.0.1:9100"]);
        assert_eq!(guessed("printer.lab:8631"), ["ipp://printer.lab:8631/ipp/print", "ipp://printer.lab:8631/"]);
        assert_eq!(guessed("printer.lab/printers/office"), ["ipp://printer.lab/printers/office"]);
        assert_eq!(guessed("10.77.0.9:9100"), ["socket://10.77.0.9:9100"]);
        assert_eq!(guessed("ipp://10.77.0.1/a"), ["ipp://10.77.0.1/a"]);
    }

    #[test]
    fn what_is_no_address_is_named() {
        let wrong = |text: &str| Address::guess(text).unwrap_err().to_string();
        assert_eq!(wrong(""), "the address names no printer");
        assert_eq!(wrong("ipp://"), "the address names no printer");
        assert_eq!(wrong("socket://10.77.0.9:9100/path"), "the address names no printer");
        assert_eq!(wrong("lpd://10.77.0.9"), "the address of a printer begins with ipp://, ipps:// or socket://, or with nothing of the kind");
        assert_eq!(wrong("printer.lab:0"), "the port in the address is not a number from 1 to 65535");
        assert_eq!(wrong("my printer"), "the address has a sign in it that cannot be in an address");
        assert_eq!(wrong(&"a.".repeat(400)), "the address is too long");
        assert!(Address::parse("10.77.0.1").is_err() && Address::parse("ipp://ä.lab/").is_err());
    }

    #[test]
    fn people_are_told_how_it_is_connected() {
        let said = |text: &str| duffos_lang::Said::of(&Address::parse(text).unwrap()).to_string();
        assert_eq!(said("ipp://10.77.0.1/ipp/print"), "10.77.0.1, over IPP");
        assert_eq!(said("ipps://printer.lab/ipp/print"), "printer.lab, encrypted");
        assert_eq!(said("socket://10.77.0.9:9100"), "10.77.0.9, port 9100");
    }
}
