//! What the registry says about the firewall as a whole: its mode, which networks are at home, and the rules of
//! the programs that come with the system.
//!
//! ```text
//! system/firewall/mode = ask
//! system/firewall/answer pings = yes
//! system/firewall/networks/52-55-0a-00-02-02 10.0.2.0-24 = home
//! user/firewall/system/curl.app = ["block tracker.example"]
//! ```
//!
//! The rules of any other program are beside what else was said about it ([`crate::identity`]).

use alloc::format;
use alloc::string::String;

use duffos_net::addr::network_of;
pub use duffos_net::firewall::Network;
pub use duffos_net::{Ipv4, Mac};
use duffos_registry::key;

use crate::identity::{PERMISSIONS, REACHES, Whose};
use crate::reach::Said;

/// Where the mode is, and whether a device at home gets an answer to a ping (yes, if nothing is there).
pub const MODE: &str = "system/firewall/mode";
pub const ANSWER_PINGS: &str = "system/firewall/answer pings";
/// What the networks lie below that somebody has said something about.
pub const NETWORKS: &str = "system/firewall/networks";
/// What the rules of the programs of the system lie below, in the branch of the user as in that of the computer.
const SYSTEM: &str = "firewall/system";

/// Whether the registry has something at this key that tells where somebody goes on the network, or where the computer
/// was: the rules of a program, and the networks. The log, which everybody can read, does not say what it is.
pub fn tells_where(key: &str) -> bool {
    let is = |name: Option<&str>, words: &[&str]| name.is_some_and(|name| words.iter().any(|word| name.eq_ignore_ascii_case(word)));
    let mut names = key.split('/').map(str::trim);
    if !is(names.next(), &[Whose::User.branch(), Whose::Computer.branch()]) {
        return false;
    }
    match names.next() {
        name if is(name, &["firewall"]) => is(names.next(), &["networks", "system"]),
        name if is(name, &[PERMISSIONS]) => is(names.next_back(), &[REACHES]),
        _ => false,
    }
}

/// What is done where the rules say nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// The user is asked.
    #[default]
    Ask,
    /// Only what was allowed gets out. Nobody is asked.
    Allowed,
    /// Nothing gets out or in, as if the cable was not there.
    Blocked,
}

/// What becomes of something that a program wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Yes,
    No,
    Ask,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Ask, Mode::Allowed, Mode::Blocked];

    /// The word in the registry.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Ask => "ask",
            Mode::Allowed => "allowed",
            Mode::Blocked => "blocked",
        }
    }

    /// Reads that word. `None` for any other: [`Mode::default`] lets nothing through that nobody has allowed.
    pub fn read(text: &str) -> Option<Mode> {
        Self::ALL.into_iter().find(|mode| mode.name() == text)
    }

    /// What becomes of something about which the rules say `said`. Who `comes_with_the_system` is allowed what
    /// nobody has said anything about.
    pub fn decide(self, said: Said, comes_with_the_system: bool) -> Decision {
        match (self, said) {
            (Mode::Blocked, _) | (_, Said::No) => Decision::No,
            (_, Said::Yes) => Decision::Yes,
            (_, Said::Nothing) if comes_with_the_system => Decision::Yes,
            (Mode::Allowed, Said::Nothing) => Decision::No,
            (Mode::Ask, Said::Nothing) => Decision::Ask,
        }
    }
}

/// The key of the list with the rules of a program of the system, whose `file` is known by its name. `None` for a name
/// that no key can have.
pub fn rules_of_the_system(whose: Whose, file: &str) -> Option<String> {
    let name = file.rsplit('/').next().unwrap_or(file);
    key::normalize(&format!("{}/{name}", below_the_system(whose))).ok()
}

/// The key that the rules of all programs of the system lie below, each at the name of its file.
pub fn below_the_system(whose: Whose) -> String {
    format!("{}/{SYSTEM}", whose.branch())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_decides_what_the_rules_leave_open() {
        for (mode, said, comes_with_the_system, expected) in [
            (Mode::Ask, Said::Yes, false, Decision::Yes),
            (Mode::Ask, Said::No, false, Decision::No),
            (Mode::Ask, Said::Nothing, false, Decision::Ask),
            (Mode::Ask, Said::Nothing, true, Decision::Yes),
            (Mode::Ask, Said::No, true, Decision::No),
            (Mode::Allowed, Said::Yes, false, Decision::Yes),
            (Mode::Allowed, Said::Nothing, false, Decision::No),
            (Mode::Allowed, Said::Nothing, true, Decision::Yes),
            (Mode::Allowed, Said::No, true, Decision::No),
            (Mode::Blocked, Said::Yes, false, Decision::No),
            (Mode::Blocked, Said::Nothing, true, Decision::No),
        ] {
            assert_eq!(mode.decide(said, comes_with_the_system), expected, "{mode:?} {said:?} {comes_with_the_system}");
        }
        for mode in Mode::ALL {
            assert_eq!(Mode::read(mode.name()), Some(mode));
        }
        assert_eq!((Mode::read("block"), Mode::read(""), Mode::default()), (None, None, Mode::Ask));
    }

    #[test]
    fn a_network_is_known_by_its_router_and_its_addresses() {
        let router = Mac([0x52, 0x55, 0x0a, 0, 2, 2]);
        let place = Place::new(router, Ipv4::new(10, 0, 2, 15), 24).unwrap();
        assert_eq!(place.key(), "system/firewall/networks/52-55-0a-00-02-02 10.0.2.0-24");
        assert_eq!(key::normalize(&place.key()).as_ref(), Ok(&place.key()));
        assert_eq!((place.shown().as_str(), place.router()), ("10.0.2.0/24", router));
        // The same for every computer in it, and another one with another router or other addresses.
        assert_eq!(Place::new(router, Ipv4::new(10, 0, 2, 99), 24), Some(place));
        assert_ne!(Place::new(Mac([0x52, 0x55, 0x0a, 0, 2, 3]), Ipv4::new(10, 0, 2, 15), 24), Some(place));
        assert_ne!(Place::new(router, Ipv4::new(10, 0, 3, 15), 24), Some(place));
        assert_ne!(Place::new(router, Ipv4::new(10, 0, 2, 15), 16), Some(place));
        // Without a router that can be told there is no such network, and what nobody knows is public.
        for nobody in [Mac([0; 6]), Mac::BROADCAST] {
            assert_eq!(Place::new(nobody, Ipv4::new(10, 0, 2, 15), 24), None);
        }
        assert_eq!(Place::of_key(&place.key()), Some(place));
        assert_eq!(Place::of_key("System/Firewall/Networks/52-55-0A-00-02-02 10.0.2.0-24"), Some(place));
        for wrong in [
            "", "system/firewall/networks", "system/firewall/networks/", "system/firewall/networks/52-55-0a-00-02-02",
            "system/firewall/networks/52-55-0a-00-02 10.0.2.0-24", "system/firewall/networks/52-55-0a-00-02-02-03 10.0.2.0-24",
            "system/firewall/networks/52-55-0a-00-02-02 10.0.2.1-24", "system/firewall/networks/52-55-0a-00-02-02 10.0.2.0-99",
            "system/firewall/networks/+2-55-0a-00-02-02 10.0.2.0-24", "user/firewall/networks/52-55-0a-00-02-02 10.0.2.0-24",
        ] {
            assert_eq!(Place::of_key(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn only_one_word_says_that_a_network_is_at_home() {
        assert_eq!(read_network(Some("home")), Network::Home);
        for text in [None, Some("public"), Some("Home"), Some(""), Some("home ")] {
            assert_eq!(read_network(text), Network::Public, "{text:?}");
        }
        assert_eq!((network_name(Network::Home), network_name(Network::Public)), ("home", "public"));
    }

    #[test]
    fn a_program_of_the_system_is_known_by_the_name_of_its_file() {
        assert_eq!(rules_of_the_system(Whose::User, "/System/Apps/curl.app").as_deref(), Some("user/firewall/system/curl.app"));
        assert_eq!(rules_of_the_system(Whose::Computer, "update.app").as_deref(), Some("system/firewall/system/update.app"));
        assert_eq!(rules_of_the_system(Whose::User, "/System/Apps/"), None);
        assert_eq!(below_the_system(Whose::User), "user/firewall/system");
    }

    #[test]
    fn what_tells_where_somebody_goes_is_known_by_its_key() {
        for key in [
            "system/permissions/files/0123/reaches", "User/Permissions/makers/0123/chat/Reaches", "user/firewall/system/curl.app",
            "system/firewall/system", "System/Firewall/Networks/52-55-0A-00-02-02 10.0.2.0-24",
        ] {
            assert!(tells_where(key), "{key}");
        }
        for key in [MODE, ANSWER_PINGS, "system/firewall", "system/permissions/files/0123/may", "system/permissions", "apps/firewall/system", "types/reaches", ""] {
            assert!(!tells_where(key), "{key}");
        }
    }
}
