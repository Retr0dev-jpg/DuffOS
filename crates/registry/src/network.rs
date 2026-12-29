//! The settings of the network, as the registry holds them.
//!
//! Nine values under `system/network`: the address of the computer (from
//! the network, or set by hand with its mask, its gateway and its name
//! server), whether it has addresses of IPv6 as well, the name of the
//! computer, and three about the time from the network. This module names them, reads them into the one structure the
//! kernel works with ([`Network`]), and gives the values to write when
//! Settings changes one. The kernel and the Settings program both read the
//! values here, in the same way.
//!
//! As with the other settings of the system, a value that is not what its
//! key is for stays in the registry as it is and is named by [`read`]. For
//! the address that is more than a matter of one value: an address by hand
//! has to make sense together with its mask and its gateway, and where it
//! does not, [`Address::Unusable`] says that none of it can be used.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use duffos_net::addr::{self, Ipv4, Manual, ManualError};
use duffos_net::clock::TimeZone;

use crate::Value;
use crate::system::Unusable;

/// The address of the computer: `automatic` (a DHCP server gives one), or
/// an address such as `192.168.1.50`.
pub const ADDRESS: &str = "system/network/address";
/// The mask that goes with an address set by hand: `255.255.255.0`.
pub const MASK: &str = "system/network/mask";
/// The gateway that goes with an address set by hand, or `none`.
pub const GATEWAY: &str = "system/network/gateway";
/// The name server that goes with an address set by hand, or `none`.
pub const DNS: &str = "system/network/dns";
/// Whether the computer has addresses of IPv6 as well, where a router offers them: yes or no.
pub const IPV6: &str = "system/network/ipv6";
/// The name of the computer on the network.
pub const COMPUTER_NAME: &str = "system/network/computer name";
/// Whether the clock is set from the network: yes or no.
pub const TIME_FROM_NETWORK: &str = "system/network/time from the network";
/// The server that is asked for the time: a name or an address.
pub const TIME_SERVER: &str = "system/network/time server";
/// The zone of the clock: `automatic`, a place such as `Rome`, whose summer time
/// counts then, or what the clock shows ahead of UTC all year round, `+01:00`.
pub const TIME_ZONE: &str = "system/network/time zone";

/// Every key of the network, for those who watch them.
pub const KEYS: [&str; 9] = [
    ADDRESS,
    MASK,
    GATEWAY,
    DNS,
    IPV6,
    COMPUTER_NAME,
    TIME_FROM_NETWORK,
    TIME_SERVER,
    TIME_ZONE,
];
/// The folder all of them are in.
pub const FOLDER: &str = "system/network";

/// The value that leaves a choice to the system.
pub const AUTOMATIC: &str = "automatic";
/// The value that says there is no gateway, or no name server.
pub const NONE: &str = "none";
/// The mask that holds when none is set.
pub const DEFAULT_MASK: Ipv4 = Ipv4::new(255, 255, 255, 0);
/// The time server that is asked when none is set and the DHCP server
/// names none.
pub const DEFAULT_TIME_SERVER: &str = "pool.ntp.org";

/// Where the address of the computer comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Address {
    /// From a DHCP server.
    Automatic,
    /// Set by hand.
    Manual(Manual),
    /// Set by hand, and what is set cannot be used: [`read`] names the
    /// value that is in the way.
    Unusable,
}

/// The settings of the network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub address: Address,
    pub ipv6: bool,
    pub computer_name: String,
    pub time_from_network: bool,
    /// The server to ask for the time; `None` for the one the DHCP server
    /// names, or [`DEFAULT_TIME_SERVER`].
    pub time_server: Option<String>,
    /// The zone of the clock.
    pub zone: TimeZone,
}

impl Default for Network {
    fn default() -> Self {
        Network {
            address: Address::Automatic,
            ipv6: true,
            computer_name: String::from(addr::DEFAULT_COMPUTER_NAME),
            time_from_network: true,
            time_server: None,
            zone: TimeZone::Automatic,
        }
    }
}

/// The text of a value that may have been read as a number: a computer
/// called `2001` is stored without quotes.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// An address, or none: `Some(None)` for `none`, `None` for anything else
/// that is no address.
fn optional_address(value: &Value) -> Option<Option<Ipv4>> {
    let text = value.as_text()?;
    if text.eq_ignore_ascii_case(NONE) {
        Some(None)
    } else {
        Ipv4::parse(text).map(Some)
    }
}

/// Which value an address by hand fails on, and what its key is for.
fn blame(error: ManualError) -> (&'static str, &'static str) {
    match error {
        ManualError::Address => (ADDRESS, "an address a computer can have, or automatic"),
        ManualError::NotAMachine => (
            ADDRESS,
            "the address of one computer in the network its mask gives",
        ),
        ManualError::Mask => (MASK, "a mask such as 255.255.255.0"),
        ManualError::Gateway => (GATEWAY, "an address a computer can have, or none"),
        ManualError::GatewayOutside => (
            GATEWAY,
            "an address in the network of the computer's address, or none",
        ),
        ManualError::GatewayIsSelf => (GATEWAY, "another address than the computer's own, or none"),
        ManualError::Dns => (DNS, "an address a computer can have, or none"),
    }
}

/// The settings that the values of the registry stand for. `lookup` gives
/// the value at a key, if one is stored there. Also returns the values
/// that could not be used.
pub fn read(mut lookup: impl FnMut(&str) -> Option<Value>) -> (Network, Vec<Unusable>) {
    let mut network = Network::default();
    let mut unusable = Vec::new();
    let mut pass_over = |key: &str, value, wanted| unusable.push(Unusable { key: String::from(key), value, wanted });

    // The address, and with one set by hand what goes with it.
    let address = lookup(ADDRESS);
    let by_hand = match &address {
        None => None,
        Some(value) => match value.as_text() {
            Some(text) if text.eq_ignore_ascii_case(AUTOMATIC) => None,
            Some(text) => Some(Ipv4::parse(text)),
            None => Some(None),
        },
    };
    if let (Some(parsed), Some(value)) = (by_hand, address) {
        network.address = Address::Unusable;
        let mask = lookup(MASK);
        let gateway = lookup(GATEWAY);
        let dns = lookup(DNS);
        let mask_address = match &mask {
            None => Some(DEFAULT_MASK),
            Some(value) => value.as_text().and_then(Ipv4::parse),
        };
        let gateway_address = gateway.as_ref().map_or(Some(None), optional_address);
        let dns_address = dns.as_ref().map_or(Some(None), optional_address);
        match (parsed, mask_address, gateway_address, dns_address) {
            (None, ..) => pass_over(ADDRESS, value, blame(ManualError::Address).1),
            (_, None, ..) => pass_over(
                MASK,
                mask.unwrap_or(Value::from("")),
                blame(ManualError::Mask).1,
            ),
            (_, _, None, _) => pass_over(
                GATEWAY,
                gateway.unwrap_or(Value::from("")),
                blame(ManualError::Gateway).1,
            ),
            (_, _, _, None) => pass_over(
                DNS,
                dns.unwrap_or(Value::from("")),
                blame(ManualError::Dns).1,
            ),
            (Some(parsed), Some(mask_address), Some(gateway_address), Some(dns_address)) => {
                match Manual::check(parsed, mask_address, gateway_address, dns_address) {
                    Ok(manual) => network.address = Address::Manual(manual),
                    Err(error) => {
                        let (key, wanted) = blame(error);
                        let stored = match key {
                            MASK => mask.unwrap_or(Value::Text(DEFAULT_MASK.to_string())),
                            GATEWAY => gateway.unwrap_or(Value::from(NONE)),
                            DNS => dns.unwrap_or(Value::from(NONE)),
                            _ => value,
                        };
                        pass_over(key, stored, wanted);
                    }
                }
            }
        }
    }

    if let Some(value) = lookup(IPV6) {
        match value.as_yes_no() {
            Some(yes) => network.ipv6 = yes,
            None => pass_over(IPV6, value, "yes or no"),
        }
    }
    if let Some(value) = lookup(COMPUTER_NAME) {
        match text_of(&value).filter(|name| addr::computer_name_ok(name)) {
            Some(name) => network.computer_name = name,
            None => pass_over(
                COMPUTER_NAME,
                value,
                "a name of letters, digits and -, 63 at most",
            ),
        }
    }
    if let Some(value) = lookup(TIME_FROM_NETWORK) {
        match value.as_yes_no() {
            Some(yes) => network.time_from_network = yes,
            None => pass_over(TIME_FROM_NETWORK, value, "yes or no"),
        }
    }
    if let Some(value) = lookup(TIME_SERVER) {
        match value.as_text() {
            Some(text) if text.eq_ignore_ascii_case(AUTOMATIC) => {}
            Some(text)
                if Ipv4::parse(text).is_some_and(Ipv4::is_host)
                    || (Ipv4::parse(text).is_none() && addr::name_ok(text)) =>
            {
                network.time_server = Some(text.to_ascii_lowercase());
            }
            _ => pass_over(
                TIME_SERVER,
                value,
                "the name or the address of a time server, or automatic",
            ),
        }
    }
    if let Some(value) = lookup(TIME_ZONE) {
        // `0` and `+2` are read as numbers.
        match text_of(&value).and_then(|text| TimeZone::parse(&text)) {
            Some(zone) => network.zone = zone,
            None => pass_over(TIME_ZONE, value, "a place such as Rome, a zone such as +01:00, or automatic"),
        }
    }
    (network, unusable)
}

/// The values to write for an address set by hand.
pub fn manual_values(manual: &Manual) -> Vec<(&'static str, Value)> {
    let optional = |address: Option<Ipv4>| match address {
        Some(address) => Value::Text(address.to_string()),
        None => Value::from(NONE),
    };
    vec![
        (ADDRESS, Value::Text(manual.address.to_string())),
        (MASK, Value::Text(addr::mask_of(manual.prefix).to_string())),
        (GATEWAY, optional(manual.gateway)),
        (DNS, optional(manual.dns)),
    ]
}

/// The value to write for an address from the network. The mask, the
/// gateway and the name server that were set by hand stay in the registry
/// and are not used.
pub fn automatic_values() -> Vec<(&'static str, Value)> {
    vec![(ADDRESS, Value::from(AUTOMATIC))]
}

/// The value to write for a name of the computer; `None` if the text
/// cannot be one.
pub fn name_value(name: &str) -> Option<(&'static str, Value)> {
    addr::computer_name_ok(name).then(|| (COMPUTER_NAME, Value::Text(String::from(name))))
}

/// The value to write for the switch of the time from the network.
pub fn time_value(on: bool) -> (&'static str, Value) {
    (TIME_FROM_NETWORK, Value::YesNo(on))
}

/// The value to write for the zone of the clock.
pub fn zone_value(zone: TimeZone) -> (&'static str, Value) {
    (TIME_ZONE, Value::Text(zone.to_string()))
}

/// The values that hold while nothing is stored at their keys: what the
/// Registry Editor shows for such a key. The mask, the gateway and the name
/// server count only for an address set by hand, and have none.
pub fn defaults() -> Vec<(&'static str, Value)> {
    vec![
        (ADDRESS, Value::from(AUTOMATIC)),
        (IPV6, Value::YesNo(true)),
        (COMPUTER_NAME, Value::from(addr::DEFAULT_COMPUTER_NAME)),
        (TIME_FROM_NETWORK, Value::YesNo(true)),
        (TIME_SERVER, Value::from(AUTOMATIC)),
        (TIME_ZONE, Value::from(AUTOMATIC)),
    ]
}

/// One line that says what an unusable value of the network is: for the
/// log of the system.
pub fn describe(unusable: &Unusable) -> String {
    format!("{unusable}")
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    use duffos_net::time::Zone;

    use super::*;

    fn stored(values: &[(&str, &str)]) -> BTreeMap<String, Value> {
        values
            .iter()
            .map(|(key, text)| (key.to_string(), Value::parse(text).unwrap()))
            .collect()
    }

    fn read_from(values: &[(&str, &str)]) -> (Network, Vec<Unusable>) {
        let values = stored(values);
        read(|key| values.get(key).cloned())
    }

    #[test]
    fn nothing_stored_gives_what_holds_when_nothing_is_set() {
        let (network, unusable) = read(|_| None);
        assert_eq!(network, Network::default());
        assert_eq!(network.address, Address::Automatic);
        assert_eq!(network.computer_name, "duffos");
        assert!(network.time_from_network && network.ipv6);
        assert_eq!(network.time_server, None);
        assert_eq!(network.zone, TimeZone::Automatic);
        assert!(unusable.is_empty());
    }

    #[test]
    fn the_defaults_read_back_as_what_holds_when_nothing_is_set() {
        let values: BTreeMap<String, Value> = defaults()
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        assert_eq!(values.len(), 6);
        let (network, unusable) = read(|key| values.get(key).cloned());
        assert_eq!(network, Network::default());
        assert!(unusable.is_empty());
    }

    #[test]
    fn every_key_is_below_the_folder_and_differs_from_the_others() {
        for (index, key) in KEYS.iter().enumerate() {
            assert!(
                key.starts_with(FOLDER) && key.as_bytes()[FOLDER.len()] == b'/',
                "{key}"
            );
            assert_eq!(crate::key::normalize(key).as_deref(), Ok(*key), "{key}");
            assert!(!KEYS[index + 1..].contains(key), "{key}");
        }
    }

    #[test]
    fn every_setting_is_read_from_its_key() {
        let (network, unusable) = read_from(&[
            (ADDRESS, "192.168.1.50"),
            (MASK, "255.255.0.0"),
            (GATEWAY, "192.168.0.1"),
            (DNS, "8.8.8.8"),
            (IPV6, "no"),
            (COMPUTER_NAME, "Study-PC"),
            (TIME_FROM_NETWORK, "no"),
            (TIME_SERVER, "Time.Example.ORG"),
            (TIME_ZONE, "+05:45"),
        ]);
        assert!(unusable.is_empty(), "{unusable:?}");
        assert_eq!(
            network,
            Network {
                address: Address::Manual(Manual {
                    address: Ipv4::new(192, 168, 1, 50),
                    prefix: 16,
                    gateway: Some(Ipv4::new(192, 168, 0, 1)),
                    dns: Some(Ipv4::new(8, 8, 8, 8)),
                }),
                ipv6: false,
                computer_name: String::from("Study-PC"),
                time_from_network: false,
                time_server: Some(String::from("time.example.org")),
                zone: TimeZone::Fixed(Zone(345)),
            }
        );
    }

    #[test]
    fn an_address_by_hand_needs_nothing_but_itself() {
        let (network, unusable) = read_from(&[(ADDRESS, "10.1.2.3")]);
        assert!(unusable.is_empty());
        assert_eq!(
            network.address,
            Address::Manual(Manual {
                address: Ipv4::new(10, 1, 2, 3),
                prefix: 24,
                gateway: None,
                dns: None,
            })
        );
        let (network, unusable) =
            read_from(&[(ADDRESS, "10.1.2.3"), (GATEWAY, "None"), (DNS, "none")]);
        assert!(unusable.is_empty());
        assert!(
            matches!(network.address, Address::Manual(manual) if manual.gateway.is_none() && manual.dns.is_none())
        );
    }

    #[test]
    fn automatic_leaves_the_rest_unread() {
        // What was set by hand before is still stored, wrong as it may be.
        let (network, unusable) = read_from(&[
            (ADDRESS, "Automatic"),
            (MASK, "nonsense"),
            (GATEWAY, "1.2.3.4"),
        ]);
        assert_eq!(network.address, Address::Automatic);
        assert!(unusable.is_empty());
    }

    #[test]
    fn what_cannot_be_used_is_named() {
        let blamed = |values: &[(&str, &str)]| {
            let (network, unusable) = read_from(values);
            assert_eq!(network.address, Address::Unusable, "{values:?}");
            assert_eq!(unusable.len(), 1, "{values:?}: {unusable:?}");
            unusable[0].key.clone()
        };
        assert_eq!(blamed(&[(ADDRESS, "somewhere")]), ADDRESS);
        assert_eq!(blamed(&[(ADDRESS, "yes")]), ADDRESS);
        assert_eq!(blamed(&[(ADDRESS, "224.0.0.1")]), ADDRESS);
        assert_eq!(blamed(&[(ADDRESS, "10.1.2.0")]), ADDRESS);
        assert_eq!(
            blamed(&[(ADDRESS, "10.1.2.3"), (MASK, "255.0.255.0")]),
            MASK
        );
        assert_eq!(blamed(&[(ADDRESS, "10.1.2.3"), (MASK, "24")]), MASK);
        assert_eq!(
            blamed(&[(ADDRESS, "10.1.2.3"), (GATEWAY, "10.1.3.1")]),
            GATEWAY
        );
        assert_eq!(
            blamed(&[(ADDRESS, "10.1.2.3"), (GATEWAY, "10.1.2.3")]),
            GATEWAY
        );
        assert_eq!(
            blamed(&[(ADDRESS, "10.1.2.3"), (GATEWAY, "nowhere")]),
            GATEWAY
        );
        assert_eq!(blamed(&[(ADDRESS, "10.1.2.3"), (DNS, "0.0.0.0")]), DNS);
        assert_eq!(blamed(&[(ADDRESS, "10.1.2.3"), (DNS, "[a, b]")]), DNS);

        let (network, unusable) = read_from(&[
            (COMPUTER_NAME, "my computer"),
            (TIME_FROM_NETWORK, "sometimes"),
            (TIME_SERVER, "not a name"),
            (TIME_ZONE, "+25:00"),
            (IPV6, "6"),
        ]);
        assert_eq!(network, Network::default());
        let keys: Vec<&str> = unusable.iter().map(|one| one.key.as_str()).collect();
        assert_eq!(
            keys,
            [IPV6, COMPUTER_NAME, TIME_FROM_NETWORK, TIME_SERVER, TIME_ZONE]
        );
        // The line for the log names the key, the value and what it is for.
        assert_eq!(
            describe(&unusable[2]),
            "system/network/time from the network = sometimes is not yes or no"
        );
    }

    #[test]
    fn values_the_registry_reads_as_numbers() {
        let (network, unusable) = read_from(&[
            (COMPUTER_NAME, "2001"),
            (TIME_ZONE, "+2"),
            (TIME_SERVER, "10.77.0.1"),
        ]);
        assert!(unusable.is_empty(), "{unusable:?}");
        assert_eq!(network.computer_name, "2001");
        assert_eq!(network.zone, TimeZone::Fixed(Zone(120)));
        assert_eq!(network.time_server.as_deref(), Some("10.77.0.1"));
        let (network, unusable) =
            read_from(&[(TIME_ZONE, "automatic"), (TIME_SERVER, "automatic")]);
        assert!(unusable.is_empty());
        assert_eq!((network.zone, network.time_server), (TimeZone::Automatic, None));
        // An address that no time server can have.
        let (_, unusable) = read_from(&[(TIME_SERVER, "0.0.0.0")]);
        assert_eq!(unusable.len(), 1);
    }

    #[test]
    fn what_is_written_is_read_back() {
        let manual = Manual {
            address: Ipv4::new(192, 168, 1, 50),
            prefix: 24,
            gateway: Some(Ipv4::new(192, 168, 1, 1)),
            dns: None,
        };
        let mut values: BTreeMap<String, Value> = BTreeMap::new();
        for (key, value) in manual_values(&manual) {
            // As the file of the branch would hold it.
            values.insert(key.to_string(), Value::parse(&value.to_string()).unwrap());
        }
        let (network, unusable) = read(|key| values.get(key).cloned());
        assert!(unusable.is_empty());
        assert_eq!(network.address, Address::Manual(manual));

        for (key, value) in automatic_values() {
            values.insert(key.to_string(), value);
        }
        let (network, _) = read(|key| values.get(key).cloned());
        assert_eq!(network.address, Address::Automatic);
        // The mask that was set by hand is still there for the next time.
        assert_eq!(values.get(MASK), Some(&Value::from("255.255.255.0")));

        assert_eq!(
            name_value("Study-PC"),
            Some((COMPUTER_NAME, Value::from("Study-PC")))
        );
        assert_eq!(name_value("my computer"), None);
        assert_eq!(time_value(false), (TIME_FROM_NETWORK, Value::YesNo(false)));
        assert_eq!(zone_value(TimeZone::Fixed(Zone(-210))), (TIME_ZONE, Value::from("-03:30")));
        assert_eq!(zone_value(TimeZone::Automatic), (TIME_ZONE, Value::from(AUTOMATIC)));
        let (network, unusable) = read_from(&[(TIME_ZONE, "New York")]);
        assert!(unusable.is_empty(), "{unusable:?}");
        assert_eq!(zone_value(network.zone), (TIME_ZONE, Value::from("New York")));
    }
}
