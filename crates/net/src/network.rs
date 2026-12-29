//! Which network the computer is in, and whether somebody has said that it is one at home.

use alloc::format;
use alloc::string::String;

use crate::addr::{Ipv4, Mac, network_of};
use crate::addr6::IpAddress;
use crate::firewall::Network;
use crate::scope::Subnet;

/// What the networks lie below in the registry that somebody has said something about.
pub const NETWORKS: &str = "system/firewall/networks";

/// Which network the computer is in: the router says so by the address of its adapter, together with the addresses of four
/// bytes it gives out. Another router with the same addresses is another network.
///
/// The addresses of sixteen bytes are not among it, for a provider gives a home others from time to time. Where there are no
/// others, the network is known by its router alone. What was said about it there says nothing about it as it is with them:
/// a router can have a network for guests beside that of the house, which only the addresses tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    router: Mac,
    network: Option<(Ipv4, u8)>,
}

/// What stands in the place of the addresses for a network that has only those of sixteen bytes.
const ONLY_IPV6: &str = "ipv6";

impl Place {
    /// `address` is that of the computer. `None` if the router has no address that one adapter can have.
    pub fn new(router: Mac, address: Ipv4, prefix: u8) -> Option<Place> {
        (router.is_unicast() && prefix <= 32).then(|| Place { router, network: Some((network_of(address, prefix), prefix)) })
    }

    /// A network with no addresses but those of sixteen bytes.
    pub fn of_router(router: Mac) -> Option<Place> {
        router.is_unicast().then_some(Place { router, network: None })
    }

    /// The key of what was said about it.
    pub fn key(&self) -> String {
        let router = format!("{}", self.router).replace(':', "-");
        match self.network {
            Some((network, prefix)) => format!("{NETWORKS}/{router} {network}-{prefix}"),
            None => format!("{NETWORKS}/{router} {ONLY_IPV6}"),
        }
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
        let place = match network.split_once('-') {
            Some((network, prefix)) => Place::new(Mac(bytes), Ipv4::parse(network)?, prefix.parse().ok()?)?,
            None => Place::of_router(Mac(bytes))?,
        };
        // Whatever else is written there is another key.
        place.key().eq_ignore_ascii_case(key).then_some(place)
    }

    /// What it is called: the addresses it gives out.
    pub fn shown(&self) -> String {
        self.network.map_or_else(|| String::from("IPv6"), |(network, prefix)| format!("{network}/{prefix}"))
    }

    pub fn router(&self) -> Mac {
        self.router
    }

    /// Whether it is known by such an address of the computer. Whoever is told of the network is told of one like that, and
    /// makes the same key of the two.
    pub fn is_known_by(&self, own: &Subnet) -> bool {
        self.network.is_some() == matches!(own.address.plain(), IpAddress::V4(_))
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
