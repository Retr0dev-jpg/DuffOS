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

pub use duffos_net::firewall::{Network, Open};
pub use duffos_net::network::{NETWORKS, Place, network_name, read_network};
pub use duffos_net::{Ipv4, Mac};
use duffos_registry::key;

use crate::identity::{PERMISSIONS, REACHES, Whose};
use crate::reach::{Entrance, Said};

/// Where the mode is, and whether a device at home gets an answer to a ping (yes, if nothing is there).
pub const MODE: &str = "system/firewall/mode";
pub const ANSWER_PINGS: &str = "system/firewall/answer pings";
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

    /// For whom a port of a program is open about which the rules say `said`. `None` if the user is to be asked. Whoever
    /// `comes_with_the_system` is open to everybody as long as nobody has said anything at all.
    pub fn decide_entrance(self, said: Entrance, comes_with_the_system: bool) -> Option<Open> {
        let is_untouched = said.local == Said::Nothing && said.internet == Said::Nothing;
        match self {
            Mode::Blocked => Some(Open::default()),
            _ if is_untouched && comes_with_the_system => Some(Open::EVERYBODY),
            Mode::Ask if said.is_unsaid() => None,
            _ => Some(said.open()),
        }
    }
}

/// What the log says of this key when what is there has changed. In which networks the computer was, it leaves out.
pub fn shown_in_log(key: &str) -> &str {
    let is_below = key.get(..NETWORKS.len()).is_some_and(|start| start.eq_ignore_ascii_case(NETWORKS));
    if is_below && key.len() > NETWORKS.len() { "system/firewall/networks (one of them)" } else { key }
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

#[cfg(test)]
mod tests {
    use duffos_net::IpAddress;
    use duffos_net::scope::Subnet;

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
    fn a_mode_decides_for_whom_a_port_is_open() {
        let (nobody, home, all) = (Open::default(), Open { local: true, internet: false }, Open::EVERYBODY);
        let said = |local, internet| Entrance { local, internet };
        let (yes, no, nothing) = (Said::Yes, Said::No, Said::Nothing);
        for (said, asked, allowed, of_the_system) in [
            (said(nothing, nothing), None, nobody, all),
            (said(yes, nothing), Some(home), home, home),
            (said(yes, yes), Some(all), all, all),
            (said(yes, no), Some(home), home, home),
            (said(no, nothing), Some(nobody), nobody, nobody),
            (said(no, no), Some(nobody), nobody, nobody),
            (said(nothing, no), None, nobody, nobody),
        ] {
            assert_eq!(Mode::Ask.decide_entrance(said, false), asked, "{said:?}");
            assert_eq!(Mode::Allowed.decide_entrance(said, false), Some(allowed), "{said:?}");
            assert_eq!(Mode::Allowed.decide_entrance(said, true), Some(of_the_system), "{said:?}");
            for is_of_the_system in [false, true] {
                assert_eq!(Mode::Blocked.decide_entrance(said, is_of_the_system), Some(nobody), "{said:?}");
            }
        }
        // Somebody has refused the Internet to a sample, and nobody has said anything about the home: he is asked.
        assert_eq!(Mode::Ask.decide_entrance(said(nothing, no), true), None);
        assert_eq!(Mode::Ask.decide_entrance(said(nothing, nothing), true), Some(all));
    }

    #[test]
    fn the_log_does_not_say_in_which_networks_the_computer_was() {
        let short = "system/firewall/networks (one of them)";
        for (key, expected) in [
            ("system/firewall/networks/52-55-0a-00-02-02 10.0.2.0-24", short),
            ("System/Firewall/Networks/52-55-0a-00-02-02 10.0.2.0-24", short),
            (NETWORKS, NETWORKS),
            (MODE, MODE),
            ("user/firewall/system/curl.app", "user/firewall/system/curl.app"),
        ] {
            assert_eq!(shown_in_log(key), expected);
        }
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
            assert_eq!(Place::of_router(nobody), None);
        }
        // Where there are only addresses of sixteen bytes, and it is another one than with those of four.
        let alone = Place::of_router(router).unwrap();
        assert_eq!((alone.key().as_str(), alone.shown().as_str()), ("system/firewall/networks/52-55-0a-00-02-02 ipv6", "IPv6"));
        assert_eq!(key::normalize(&alone.key()).as_ref(), Ok(&alone.key()));
        assert_eq!(Place::of_key(&alone.key()), Some(alone));
        assert_ne!(alone, place);
        // Whoever is told of it makes the same of an address and the router, so it has to be an address of this kind.
        for (own, prefix, known_by) in [("10.0.2.15", 24, place), ("2001:db8:77::5", 64, alone), ("fd00:77::5", 128, alone)] {
            let own = Subnet { address: IpAddress::parse(own).unwrap(), prefix };
            assert_eq!([place, alone].map(|one| one.is_known_by(&own)), [place, alone].map(|one| one == known_by), "{own:?}");
        }
        assert_eq!(Place::of_key(&place.key()), Some(place));
        assert_eq!(Place::of_key("System/Firewall/Networks/52-55-0A-00-02-02 10.0.2.0-24"), Some(place));
        for wrong in [
            "", "system/firewall/networks", "system/firewall/networks/", "system/firewall/networks/52-55-0a-00-02-02",
            "system/firewall/networks/52-55-0a-00-02 10.0.2.0-24", "system/firewall/networks/52-55-0a-00-02-02-03 10.0.2.0-24",
            "system/firewall/networks/52-55-0a-00-02-02 10.0.2.1-24", "system/firewall/networks/52-55-0a-00-02-02 10.0.2.0-99",
            "system/firewall/networks/52-55-0a-00-02-02 ipv4", "system/firewall/networks/52-55-0a-00-02-02 ",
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
