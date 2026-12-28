//! Which network the computer is in, and whether somebody has said that it is one at home.

use alloc::format;
use alloc::string::String;

use crate::addr::{Ipv4, Mac, network_of};
use crate::firewall::Network;

/// What the networks lie below in the registry that somebody has said something about.
pub const NETWORKS: &str = "system/firewall/networks";

/// Which network the computer is in: the router says so by the address of its adapter, together with the addresses
/// it gives out. Another router with the same addresses is another network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    router: Mac,
    network: Ipv4,
    prefix: u8,
}

impl Place {
    /// `address` is that of the computer. `None` if the router has no address that one adapter can have.
    pub fn new(router: Mac, address: Ipv4, prefix: u8) -> Option<Place> {
        (router.is_unicast() && prefix <= 32).then(|| Place { router, network: network_of(address, prefix), prefix })
    }

    /// The key of what was said about it.
    pub fn key(&self) -> String {
        let router = format!("{}", self.router).replace(':', "-");
        format!("{NETWORKS}/{router} {}-{}", self.network, self.prefix)
    }

    /// Reads such a key, for whoever shows all networks there are.
    pub fn of_key(key: &str) -> Option<Place> {
        let start = key.get(..NETWORKS.len()).filter(|start| start.eq_ignore_ascii_case(NETWORKS))?;
        let (router, network) = key[start.len()..].strip_prefix('/')?.split_once(' ')?;
        let mut bytes = [0; 6];
        let mut parts = router.split('-');
        for byte in &mut bytes {
            *byte = u8::from_str_radix(parts.next().filter(|part| part.len() == 2)?, 16).ok()?;
        }
        let (network, prefix) = network.split_once('-')?;
        let place = Place::new(Mac(bytes), Ipv4::parse(network)?, prefix.parse().ok()?)?;
        // Whatever else is written there is another key.
        place.key().eq_ignore_ascii_case(key).then_some(place)
    }

    /// What it is called: the addresses it gives out.
    pub fn shown(&self) -> String {
        format!("{}/{}", self.network, self.prefix)
    }

    pub fn router(&self) -> Mac {
        self.router
    }
}

/// The word in the registry for what kind of network one is.
pub fn network_name(network: Network) -> &'static str {
    match network {
        Network::Home => "home",
        Network::Public => "public",
    }
}

/// Reads that word, or that there is none. Any other one is as good as none, and nobody comes in.
pub fn read_network(text: Option<&str>) -> Network {
    if text == Some(network_name(Network::Home)) { Network::Home } else { Network::Public }
}
