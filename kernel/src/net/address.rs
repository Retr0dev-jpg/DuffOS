//! The address of the computer: from a DHCP server or set by hand, kept
//! while the cable is in, and given up when it is not.
//!
//! The DHCP client is `smoltcp`'s. It says "configured" and "deconfigured"
//! and nothing else, so two things are read from the packets themselves,
//! which the client hands over with every acknowledgement: how long the
//! address was given for, and the time servers the DHCP server names.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::net::Ipv4Addr;

use duffos_abi::Error;
use duffos_net::addr::{Manual, mask_of};
use duffos_net::{Ipv4, Source, words};
use duffos_registry::network::{self, Address, Network};
use smoltcp::socket::{Socket, dhcpv4, udp};
use smoltcp::time::Duration;
use smoltcp::wire::{
    DHCP_CLIENT_PORT, DHCP_SERVER_PORT, DhcpMessageType, DhcpOption, DhcpPacket, DhcpRepr, EthernetAddress, IpAddress,
    IpCidr,
};

use super::{Lease, Net, kick, millis, sockets, with};
use crate::klog::{log_info, log_ok, log_warn};
use crate::room::{self, Joined};
use crate::{registry, task};

/// The DHCP option with the name of the computer.
const OPTION_HOST_NAME: u8 = 12;
/// The DHCP option with the time servers.
const OPTION_TIME_SERVERS: u8 = 42;
/// The DHCP option with the length of the lease.
const OPTION_LEASE: u8 = 51;
/// What the DHCP server is asked for: the mask, the gateway, the name
/// servers and the time servers.
static WANTED: [u8; 4] = [1, 3, 6, OPTION_TIME_SERVERS];
/// How long a DHCP server may stay silent before the log says so.
const NO_ANSWER_MS: u64 = 10_000;
/// How often a server is asked while none answers, in seconds.
const ASK_AGAIN_S: u64 = 5;
/// How long an address is kept that the user asked to have renewed and
/// that no server has confirmed yet.
const RENEW_BY_HAND_MS: u64 = 12_000;
/// How long the calls that renew or give back an address wait.
const RENEW_WAIT_MS: u64 = 15_000;
const RELEASE_WAIT_MS: u64 = 1_000;
/// A step of such a wait.
const STEP_MS: u64 = 20;

/// What a DHCP server gave, taken out of the client's hands.
struct Granted {
    lease: Lease,
}

fn v4(address: Ipv4Addr) -> Ipv4 {
    Ipv4(address.octets())
}

/// Of which connections an end is lost with the address of four bytes. Those over IPv6 have nothing to do with that one.
fn is_of_four(own: duffos_net::IpAddress) -> bool {
    matches!(own, duffos_net::IpAddress::V4(_))
}

fn to_v4(address: Ipv4) -> Ipv4Addr {
    Ipv4Addr::from(address.0)
}

/// The gateway and the name servers of an address, for a line of the log.
fn with_what(lease: &Lease) -> String {
    let gateway = lease.gateway.map_or(String::from("no gateway"), |gateway| format!("gateway {gateway}"));
    let dns = match lease.dns.as_slice() {
        [] => String::from("no DNS server"),
        servers => format!("DNS {}", servers.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")),
    };
    format!("{gateway}; {dns}")
}

impl Net {
    /// Reads the settings of the network from the registry and acts on
    /// what has changed.
    pub(super) fn read_settings(&mut self, now_ms: u64) {
        let first = !self.settled;
        self.settled = true;
        let (mut wanted, unusable) = network::read(|key| registry::read(key).ok().flatten());
        if wanted.address == Address::Unusable {
            // At the start the computer asks a DHCP server instead; later
            // the address stays as it was.
            wanted.address = if first { Address::Automatic } else { self.settings.address };
        }
        // Without memory for the text it is the same as before.
        if let Ok(words) = room::text(|text| write!(text, "{}", Joined("; ", || unusable.iter())))
            && words != self.told_unusable
        {
            if !words.is_empty() {
                let instead = match wanted.address {
                    Address::Manual(_) => "the address stays as it was, and for the rest what holds when nothing is set is in use",
                    _ => "what holds when nothing is set is in use instead",
                };
                log_warn!("Network settings — {words}; {instead}");
            }
            self.told_unusable = words;
        }
        let before: Network = core::mem::replace(&mut self.settings, wanted);

        self.set_six(self.settings.ipv6);
        let name_changed = before.computer_name != self.settings.computer_name;
        if first || name_changed {
            self.name_the_computer();
        }
        if first || before.address != self.settings.address {
            match self.settings.address {
                Address::Manual(manual) => self.set_by_hand(manual, now_ms),
                _ => self.ask_dhcp(now_ms, first),
            }
        } else if name_changed && self.dhcp.is_some() && self.lease.is_some() {
            // The server hears the new name with the next request, which
            // is made now.
            log_info!("The name of the computer is now {}; the DHCP server is told", self.settings.computer_name);
            self.renew(now_ms);
        }
        if first
            || before.time_from_network != self.settings.time_from_network
            || before.time_server != self.settings.time_server
            || before.zone != self.settings.zone
        {
            self.time.restart(now_ms);
        }
    }

    /// Gives the DHCP client the name of the computer to send.
    fn name_the_computer(&mut self) {
        // The client keeps the options for as long as it lives, which is
        // as long as the system runs: a new name gets new memory, and the
        // few bytes of the old one are not given back.
        let name: &'static [u8] = Box::leak(self.settings.computer_name.clone().into_bytes().into_boxed_slice());
        let options: &'static [DhcpOption<'static>] = Box::leak(Box::new([DhcpOption {
            kind: OPTION_HOST_NAME,
            data: name,
        }]));
        if self.dhcp.is_none() && self.parked_dhcp.is_none() {
            let mut client = dhcpv4::Socket::new();
            client.set_parameter_request_list(&WANTED);
            // Room for the acknowledgements, which are read for what the
            // client does not tell.
            client.set_receive_packet_buffer(Box::leak(vec![0u8; 1500].into_boxed_slice()));
            let mut retry = client.get_retry_config();
            retry.discover_timeout = Duration::from_secs(ASK_AGAIN_S);
            client.set_retry_config(retry);
            self.parked_dhcp = Some(client);
        }
        match self.dhcp {
            Some(handle) => self.sockets.get_mut::<dhcpv4::Socket>(handle).set_outgoing_options(options),
            None => {
                if let Some(client) = &mut self.parked_dhcp {
                    client.set_outgoing_options(options);
                }
            }
        }
    }

    /// Puts the DHCP client to work, from the beginning.
    fn start_dhcp(&mut self, now_ms: u64) {
        if let Some(mut client) = self.parked_dhcp.take() {
            client.reset();
            self.dhcp = Some(self.sockets.add(client));
        } else if let Some(handle) = self.dhcp {
            self.sockets.get_mut::<dhcpv4::Socket>(handle).reset();
        }
        // The reset leaves "deconfigured" to be read; it says nothing new.
        if let Some(handle) = self.dhcp {
            let _ = self.sockets.get_mut::<dhcpv4::Socket>(handle).poll();
        }
        self.released = false;
        self.renew_by_hand_ms = None;
        self.asking_since_ms = self.link.up.then_some(now_ms);
        self.told_no_answer = false;
    }

    /// Takes the DHCP client out of work.
    fn park_dhcp(&mut self) {
        if let Some(handle) = self.dhcp.take()
            && let Socket::Dhcpv4(client) = self.sockets.remove(handle)
        {
            self.parked_dhcp = Some(client);
        }
        self.asking_since_ms = None;
        self.renew_by_hand_ms = None;
    }

    /// The address comes from a DHCP server from now on.
    fn ask_dhcp(&mut self, now_ms: u64, first: bool) {
        if self.lease.as_ref().is_some_and(|lease| lease.source == Source::Manual) {
            let address = self.lease.as_ref().map(|lease| lease.address).unwrap_or_default();
            self.drop_address();
            log_info!("The address {address} that was set by hand is no longer used; a DHCP server is asked");
        } else if !first {
            log_info!("The address comes from a DHCP server from now on");
        }
        self.start_dhcp(now_ms);
    }

    /// The address is the one set by hand from now on.
    fn set_by_hand(&mut self, manual: Manual, now_ms: u64) {
        self.park_dhcp();
        self.released = false;
        let lease = Lease {
            address: manual.address,
            prefix: manual.prefix,
            gateway: manual.gateway,
            dns: manual.dns.into_iter().collect(),
            source: Source::Manual,
            server: None,
            seconds: 0,
            since_ms: now_ms,
            time_servers: Vec::new(),
        };
        log_ok!(
            "Set the address by hand ({}/{}, mask {}; {})",
            lease.address,
            lease.prefix,
            mask_of(lease.prefix),
            with_what(&lease)
        );
        self.use_address(lease);
        self.time.restart(now_ms);
    }

    /// Makes an address the one the stack uses.
    fn use_address(&mut self, lease: Lease) {
        let changed = self.lease.as_ref().is_none_or(|old| old.address != lease.address);
        let address = IpCidr::new(IpAddress::Ipv4(to_v4(lease.address)), lease.prefix);
        self.iface.update_ip_addrs(|addresses| {
            addresses.retain(|own| !matches!(own, IpCidr::Ipv4(_)));
            // It goes to the front, where there is always room: the others have their own.
            let _ = addresses.insert(0, address);
        });
        match lease.gateway {
            Some(gateway) => {
                let _ = self.iface.routes_mut().add_default_ipv4_route(to_v4(gateway));
            }
            None => {
                self.iface.routes_mut().remove_default_ipv4_route();
            }
        }
        if changed {
            self.port.forget_those_of_four();
        }
        self.lease = Some(lease);
        self.use_servers();
    }

    /// The computer has no address any more.
    pub(super) fn drop_address(&mut self) {
        self.iface.update_ip_addrs(|addresses| addresses.retain(|own| !matches!(own, IpCidr::Ipv4(_))));
        self.iface.routes_mut().remove_default_ipv4_route();
        self.port.forget_those_of_four();
        self.lease = None;
        self.use_servers();
    }

    /// Looks at the cable, and acts when it went in or out.
    pub(super) fn check_link(&mut self, now_ms: u64) {
        self.link_checked_ms = now_ms;
        let mut link = self.port.adapter.link();
        // For the firewall that blocks everything there is no cable.
        link.up &= !self.is_blocked;
        self.counters = self.port.adapter.counters();
        let (was_up, is_up) = (self.link.up, link.up);
        self.link = link;
        self.port.link_up = is_up;
        if is_up && !was_up {
            if core::mem::take(&mut self.was_blocked) {
                log_info!("Network is not blocked by the firewall any more ({link})");
            } else if self.link_seen {
                log_info!("Network cable is in ({link})");
            } else {
                log_info!("Network link is up ({link})");
            }
            self.link_seen = true;
            if self.dhcp.is_some() {
                self.start_dhcp(now_ms);
            }
            self.time.restart(now_ms);
        } else if was_up && !is_up {
            let ended = self.table.abort_connections(&mut self.sockets, |_| true);
            let connections = match ended {
                0 => String::from("no connection was open"),
                count => format!("{} ended", words::count(count as u64, "connection", "connections")),
            };
            self.was_blocked = self.is_blocked;
            let what = if self.is_blocked { "is blocked by the firewall" } else { "cable is out" };
            match self.lease.clone() {
                Some(lease) if lease.source == Source::Dhcp => {
                    self.drop_address();
                    log_info!("Network {what} (gave up {}; {connections})", lease.address);
                }
                _ => log_info!("Network {what} ({connections})"),
            }
            self.port.forget();
            self.whereabouts.is_cut_off();
            self.asking_since_ms = None;
            self.renew_by_hand_ms = None;
        }
    }

    /// Takes what the DHCP client has to say.
    pub(super) fn dhcp_events(&mut self, now_ms: u64) {
        let Some(handle) = self.dhcp else {
            return;
        };
        let granted = match self.sockets.get_mut::<dhcpv4::Socket>(handle).poll() {
            None => return,
            Some(dhcpv4::Event::Deconfigured) => None,
            Some(dhcpv4::Event::Configured(config)) => {
                let mut seconds = 0;
                let mut time_servers = Vec::new();
                if let Some(packet) = &config.packet {
                    for option in packet.options() {
                        match (option.kind, option.data) {
                            (OPTION_LEASE, &[a, b, c, d]) => seconds = u32::from_be_bytes([a, b, c, d]),
                            (OPTION_TIME_SERVERS, data) => {
                                time_servers = data
                                    .as_chunks::<4>()
                                    .0
                                    .iter()
                                    .map(|&server| Ipv4(server))
                                    .filter(|server| server.is_host())
                                    .collect();
                            }
                            _ => {}
                        }
                    }
                }
                Some(Granted {
                    lease: Lease {
                        address: v4(config.address.address()),
                        prefix: config.address.prefix_len(),
                        gateway: config.router.map(v4),
                        dns: config.dns_servers.iter().copied().map(v4).collect(),
                        source: Source::Dhcp,
                        server: Some(v4(config.server.address)),
                        seconds,
                        since_ms: now_ms,
                        time_servers,
                    },
                })
            }
        };
        match granted {
            Some(Granted { lease }) => {
                self.grants += 1;
                self.asking_since_ms = None;
                self.told_no_answer = false;
                self.renew_by_hand_ms = None;
                let server = lease.server.unwrap_or_default();
                let length = match lease.seconds {
                    0 => String::from("the server did not say for how long"),
                    seconds => format!("lease {}", words::span(seconds)),
                };
                let same = self.lease.as_ref().is_some_and(|old| {
                    old.source == Source::Dhcp
                        && (old.address, old.prefix, old.gateway, &old.dns) == (lease.address, lease.prefix, lease.gateway, &lease.dns)
                });
                if same {
                    match lease.seconds {
                        0 => log_ok!("Renewed the DHCP lease ({} from {server})", lease.address),
                        seconds => {
                            log_ok!("Renewed the DHCP lease ({} from {server}, {} more)", lease.address, words::span(seconds))
                        }
                    }
                    let time_servers_changed = self.lease.as_ref().is_some_and(|old| old.time_servers != lease.time_servers);
                    self.use_address(lease);
                    if time_servers_changed {
                        self.time.restart(now_ms);
                    }
                } else {
                    log_ok!(
                        "Got an address from DHCP ({}/{} from {server}, {length}; {})",
                        lease.address,
                        lease.prefix,
                        with_what(&lease)
                    );
                    self.use_address(lease);
                    self.time.restart(now_ms);
                }
            }
            None => {
                // The client begins again. An address the user asked to
                // have renewed is kept until a server has spoken.
                if self.renew_by_hand_ms.is_some() {
                    return;
                }
                if let Some(lease) = self.lease.clone().filter(|lease| lease.source == Source::Dhcp) {
                    self.lose_lease(&lease, now_ms);
                }
            }
        }
    }

    /// The address from DHCP is gone, and not because the cable is.
    fn lose_lease(&mut self, lease: &Lease, now_ms: u64) {
        let ended = self.table.abort_connections(&mut self.sockets, is_of_four);
        self.drop_address();
        let server = lease.server.unwrap_or_default();
        log_warn!(
            "DHCP — lost the lease of {} (it ran out, or {server} took it back; {}); asking again",
            lease.address,
            words::count(ended as u64, "connection ended", "connections ended")
        );
        self.asking_since_ms = Some(now_ms);
        self.told_no_answer = false;
    }

    /// What is due about the address without anything having come in.
    pub(super) fn address_upkeep(&mut self, now_ms: u64) {
        if let Some(deadline) = self.renew_by_hand_ms
            && now_ms >= deadline
        {
            self.renew_by_hand_ms = None;
            if let Some(lease) = self.lease.clone().filter(|lease| lease.source == Source::Dhcp) {
                self.lose_lease(&lease, now_ms);
            }
        }
        if self.dhcp.is_some() && self.lease.is_none() && self.link.up {
            let since = *self.asking_since_ms.get_or_insert(now_ms);
            if !self.told_no_answer && now_ms.saturating_sub(since) >= NO_ANSWER_MS {
                self.told_no_answer = true;
                log_warn!(
                    "DHCP — no answer from a server for {}; the network goes on asking",
                    words::span((NO_ANSWER_MS / 1000) as u32)
                );
            }
        }
    }

    /// Asks the DHCP server anew, keeping the address meanwhile.
    fn renew(&mut self, now_ms: u64) {
        let Some(handle) = self.dhcp else {
            return;
        };
        let had = self.lease.is_some();
        self.sockets.get_mut::<dhcpv4::Socket>(handle).reset();
        let _ = self.sockets.get_mut::<dhcpv4::Socket>(handle).poll();
        if had {
            self.renew_by_hand_ms = Some(now_ms + RENEW_BY_HAND_MS);
        } else {
            self.asking_since_ms = Some(now_ms);
            self.told_no_answer = false;
        }
    }

    /// The DHCP message that gives an address back, as the bytes of a
    /// datagram.
    fn release_message(&self, lease: &Lease, server: Ipv4) -> Option<Vec<u8>> {
        let mac = EthernetAddress(self.port.adapter.mac().0);
        let message = DhcpRepr {
            message_type: DhcpMessageType::Release,
            // Any number: nobody answers a release.
            transaction_id: (millis() as u32) ^ u32::from_be_bytes(lease.address.0),
            secs: 0,
            client_hardware_address: mac,
            client_ip: to_v4(lease.address),
            your_ip: Ipv4Addr::UNSPECIFIED,
            server_ip: Ipv4Addr::UNSPECIFIED,
            router: None,
            subnet_mask: None,
            relay_agent_ip: Ipv4Addr::UNSPECIFIED,
            broadcast: false,
            requested_ip: None,
            client_identifier: Some(mac),
            server_identifier: Some(to_v4(server)),
            parameter_request_list: None,
            dns_servers: None,
            max_size: None,
            lease_duration: None,
            renew_duration: None,
            rebind_duration: None,
            additional_options: &[],
        };
        let mut bytes = room::zeros(message.buffer_len()).ok()?;
        let mut packet = DhcpPacket::new_unchecked(&mut bytes[..]);
        message.emit(&mut packet).ok()?;
        Some(bytes)
    }
}

/// Why a call about the address cannot be done.
fn usable(net: &Net) -> Result<(), Error> {
    if matches!(net.settings.address, Address::Manual(_)) {
        // There is nobody to ask and nobody to give it back to.
        return Err(Error::NotAllowed);
    }
    if !net.link.up {
        return Err(Error::NoNetwork);
    }
    Ok(())
}

/// Asks the DHCP server for the address anew and waits for its answer.
/// `stop` says when the caller is being ended.
pub fn renew(stop: &dyn Fn() -> bool) -> Result<(), Error> {
    let grants = with(|net| {
        usable(net)?;
        let now_ms = millis();
        if net.dhcp.is_none() {
            log_info!("A DHCP server is asked for an address again");
            net.start_dhcp(now_ms);
        } else {
            net.renew(now_ms);
        }
        Ok(net.grants)
    })
    .ok_or(Error::NoNetwork)??;
    kick();
    let end = millis() + RENEW_WAIT_MS;
    loop {
        if with(|net| net.grants != grants && net.lease.is_some()) != Some(false) {
            return if super::is_available() { Ok(()) } else { Err(Error::NoNetwork) };
        }
        if stop() {
            return Err(Error::Interrupted);
        }
        if millis() >= end {
            return Err(Error::TimedOut);
        }
        task::wait_timeout(STEP_MS);
    }
}

/// Gives the address back to the DHCP server that gave it. Afterwards the
/// computer has none and asks for none, until [`renew`].
pub fn release(stop: &dyn Fn() -> bool) -> Result<(), Error> {
    // The message goes out as a datagram of its own, from the port of the
    // DHCP client, which is taken out of work first.
    let sender = with(|net| {
        usable(net)?;
        let lease = net.lease.clone().filter(|lease| lease.source == Source::Dhcp);
        net.park_dhcp();
        net.released = true;
        let Some(lease) = lease else {
            return Ok(None);
        };
        let server = lease.server.unwrap_or_default();
        let Some(message) = net.release_message(&lease, server) else {
            return Ok(None);
        };
        let Ok(mut socket) = sockets::udp_socket(1, [600; 2]) else {
            return Ok(None);
        };
        let sent = socket.bind(DHCP_CLIENT_PORT).is_ok()
            && socket.send_slice(&message, (IpAddress::Ipv4(to_v4(server)), DHCP_SERVER_PORT)).is_ok();
        Ok(sent.then(|| (net.sockets.add(socket), lease.address, server)))
    })
    .ok_or(Error::NoNetwork)??;
    let Some((handle, address, server)) = sender else {
        // There was nothing to give back.
        with(|net| net.drop_address());
        return Ok(());
    };
    kick();
    let end = millis() + RELEASE_WAIT_MS;
    let mut gone = false;
    while !gone && millis() < end && !stop() {
        task::wait_timeout(STEP_MS);
        gone = with(|net| net.sockets.get::<udp::Socket>(handle).send_queue() == 0) != Some(false);
    }
    with(|net| {
        net.sockets.remove(handle);
        let ended = net.table.abort_connections(&mut net.sockets, is_of_four);
        net.drop_address();
        if gone {
            log_ok!(
                "Gave the address {address} back to {server} ({}); no address is asked for until it is renewed",
                words::count(ended as u64, "connection ended", "connections ended")
            );
        } else {
            log_warn!("DHCP — {server} could not be told that {address} is given back; the address is given up all the same");
        }
    });
    kick();
    Ok(())
}
