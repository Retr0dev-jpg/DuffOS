//! The time from the network.
//!
//! Once the computer has an address, a time server is asked what time it
//! is (SNTP, one datagram each way). The answer is UTC. The clock of the
//! computer says local time on most PCs and in both virtual machines, and
//! the system knows no time zones, so the zone is taken to be what the
//! computer's clock is ahead of UTC or behind it, to the quarter of an
//! hour, unless the registry names one.
//!
//! The clock of the computer is not written then. The answer is kept in
//! memory, with the moment it came, and [`now`] counts on from it. Files
//! are stamped with [`now`], programs get it when they ask for the time,
//! and the taskbar shows it. Without the time from the network the user can
//! set the clock of the computer by hand ([`set`]).
//!
//! The server is the one the registry names; else the first the DHCP
//! server named; else `pool.ntp.org`. It is asked three times, two seconds
//! apart. After an answer it is asked again every six hours, after none
//! every five minutes.

use alloc::format;
use alloc::string::{String, ToString};
use core::net::Ipv4Addr;

use duffos_net::time::{Date, Zone};
use duffos_net::{Ipv4, sntp};
use duffos_registry::network::DEFAULT_TIME_SERVER;
use smoltcp::iface::SocketHandle;
use smoltcp::socket::dns::{self, GetQueryResultError, QueryHandle};
use smoltcp::socket::udp;
use smoltcp::wire::{DnsQueryType, IpAddress};

use super::names::v4_of;
use super::{ClockNow, Net, micros, millis, sockets};
use crate::drivers::rtc::{self, DateTime, RtcError};
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::SpinLock;
use crate::{random, registry};

/// How long one request waits for its answer, in microseconds.
const ANSWER_US: u64 = 2_000_000;
/// How often a server is asked before it is given up for now.
const TRIES: u32 = 3;
/// How long the name of the server may take, in milliseconds.
const NAME_MS: u64 = 5_000;
/// When the server is asked again after an answer, and after none.
const AGAIN_MS: u64 = 6 * 60 * 60 * 1000;
const RETRY_MS: u64 = 5 * 60 * 1000;

/// How far the clock of the computer may have gone on, in seconds, when it is
/// looked at right after it was set.
const KEPT_WITHIN_S: i64 = 5;

/// What a time server said, and when.
#[derive(Clone, Copy)]
struct Correction {
    /// UTC at the moment of the answer, in milliseconds since 1970.
    utc_ms: i64,
    /// That moment, in milliseconds since the network was started.
    at_ms: u64,
    zone: Zone,
    server: Ipv4,
}

static CORRECTION: SpinLock<Option<Correction>> = SpinLock::new("network-clock", None);

/// The date and time: from the network if a time server has answered,
/// else from the clock of the computer.
pub fn now() -> Result<DateTime, RtcError> {
    let correction = *CORRECTION.lock();
    if let Some(correction) = correction {
        let passed = millis().saturating_sub(correction.at_ms) as i64;
        let seconds = (correction.utc_ms + passed).div_euclid(1000) + correction.zone.seconds();
        if let Some(date) = Date::from_seconds(seconds) {
            return Ok(DateTime {
                year: date.year,
                month: date.month,
                day: date.day,
                hour: date.hour,
                minute: date.minute,
                second: date.second,
            });
        }
    }
    rtc::now()
}

/// The time in universal time, in seconds since the start of 1970: from the
/// network if a time server has answered, else from the clock of the computer
/// without the zone that is set. Where none is set nobody can tell how far
/// this clock is from universal time, and it is taken for it. `None` if the
/// clock cannot be read.
pub fn utc() -> Option<u64> {
    let correction = *CORRECTION.lock();
    let seconds = match correction {
        Some(correction) => {
            let passed = millis().saturating_sub(correction.at_ms) as i64;
            (correction.utc_ms + passed).div_euclid(1000)
        }
        None => {
            let (settings, _) = duffos_registry::network::read(|key| registry::read(key).ok().flatten());
            seconds_of(rtc::now().ok()?)? - settings.zone.unwrap_or(Zone::UTC).seconds()
        }
    };
    u64::try_from(seconds).ok()
}

/// Why the clock was not set.
pub enum SetError {
    /// It goes by the time from the network.
    FromNetwork,
    /// There is no such date, or the clock cannot keep the year.
    NoSuchDate,
    /// The computer has no clock that keeps what it is told.
    NoClock,
}

/// Sets the clock of the computer to what the user says it is where the
/// computer stands.
pub fn set(time: &DateTime) -> Result<(), SetError> {
    if CORRECTION.lock().is_some() {
        return Err(SetError::FromNetwork);
    }
    let before = rtc::now();
    let Some(wanted) = seconds_of(*time) else {
        return Err(SetError::NoSuchDate);
    };
    if !rtc::set(time) {
        return Err(SetError::NoSuchDate);
    }
    // Nobody answers a write to the clock: what it shows now is the answer.
    let after = rtc::now().ok().and_then(seconds_of);
    if !after.is_some_and(|after| (wanted..=wanted + KEPT_WITHIN_S).contains(&after)) {
        log_warn!("Clock — the computer does not keep the time it was set to by hand ({time})");
        return Err(SetError::NoClock);
    }
    match before {
        Ok(before) => log_ok!("Set the clock by hand ({time}; it was {before})"),
        Err(error) => log_ok!("Set the clock by hand ({time}; before, the {error})"),
    }
    Ok(())
}

/// What the clock of the computer shows, in seconds since the start of 1970,
/// taken for a time without a zone.
fn seconds_of(now: DateTime) -> Option<i64> {
    Date {
        year: now.year,
        month: now.month,
        day: now.day,
        hour: now.hour,
        minute: now.minute,
        second: now.second,
    }
    .to_seconds()
}

/// Goes back to the clock of the computer. `true` if the time had been
/// from the network.
pub(super) fn forget() -> bool {
    CORRECTION.lock().take().is_some()
}

/// Where the asking stands.
enum Stage {
    /// Nothing is under way; the next request is due at this moment.
    Rest { next_ms: u64 },
    /// The name servers are asked for the address of the time server.
    Naming {
        query: QueryHandle,
        since_ms: u64,
        name: String,
    },
    /// The time server is asked.
    Asking {
        socket: SocketHandle,
        server: Ipv4,
        /// The server as the settings name it.
        name: String,
        mark: u64,
        sent_us: u64,
        tries: u32,
    },
}

/// The state of the asking; part of [`Net`].
pub(super) struct Sync {
    stage: Stage,
    /// Begin anew: something the asking depends on has changed.
    restart: bool,
    /// The last round got no answer.
    failed: bool,
    /// The log has said so.
    told: bool,
}

impl Sync {
    pub(super) fn new() -> Self {
        Self {
            stage: Stage::Rest { next_ms: u64::MAX },
            restart: false,
            failed: false,
            told: false,
        }
    }

    /// Begins anew at the next look: there is an address now, or the
    /// settings have changed.
    pub(super) fn restart(&mut self, _now_ms: u64) {
        self.restart = true;
    }

    /// How the clock stands, for the state of the network.
    pub(super) fn now(&self, switched_on: bool) -> ClockNow {
        if !switched_on {
            return ClockNow::Off;
        }
        let correction = *CORRECTION.lock();
        match correction {
            Some(correction) => ClockNow::Set {
                server: correction.server,
                at_ms: correction.at_ms,
                zone: correction.zone,
            },
            None if self.failed => ClockNow::Failed,
            None => ClockNow::Waiting,
        }
    }
}

impl Net {
    /// Takes back whatever the asking has under way.
    fn clock_abandon(&mut self) {
        match core::mem::replace(&mut self.time.stage, Stage::Rest { next_ms: u64::MAX }) {
            Stage::Rest { .. } => {}
            Stage::Naming { query, .. } => self.sockets.get_mut::<dns::Socket>(self.dns).cancel_query(query),
            Stage::Asking { socket, .. } => {
                self.sockets.remove(socket);
            }
        }
    }

    /// The round is over without an answer.
    fn clock_failed(&mut self, now_ms: u64, why: &str) -> Stage {
        self.time.failed = true;
        if !self.time.told {
            self.time.told = true;
            let then = if CORRECTION.lock().is_some() {
                "the clock goes on from what it was set to before"
            } else {
                "the clock of the computer is used"
            };
            log_warn!("Clock — {why}; {then}");
        }
        Stage::Rest {
            next_ms: now_ms + RETRY_MS,
        }
    }

    /// Sends a request to a time server.
    fn clock_ask(&mut self, server: Ipv4, name: String, tries: u32, now_ms: u64) -> Stage {
        let port = self.table.take_port(&self.sockets);
        let Ok(mut socket) = sockets::udp_socket(2, [256; 2]) else {
            return self.clock_failed(now_ms, &format!("there is no memory to ask {name}"));
        };
        // A number that no answer can guess: the request carries it, and the
        // answer must bring it back.
        let mark = random::u64();
        let to = (IpAddress::Ipv4(Ipv4Addr::from(server.0)), sntp::PORT);
        if socket.bind(port).is_err() || socket.send_slice(&sntp::request(mark), to).is_err() {
            return self.clock_failed(now_ms, &format!("{name} cannot be asked"));
        }
        Stage::Asking {
            socket: self.sockets.add(socket),
            server,
            name,
            mark,
            sent_us: micros(),
            tries,
        }
    }

    /// A time server has answered.
    fn clock_set(&mut self, answer: sntp::Answer, server: Ipv4, sent_us: u64) {
        let now_us = micros();
        // Half of the way there and back is the way back.
        let way_back_ms = (now_us.saturating_sub(sent_us) / 2000) as i64;
        let utc_ms = answer.seconds * 1000 + answer.millis as i64 + way_back_ms;
        let utc = utc_ms.div_euclid(1000);
        let computer = rtc::now().ok().and_then(seconds_of);
        let (zone, how) = match (self.settings.zone, computer) {
            (Some(zone), _) => (zone, format!("zone {zone} as set")),
            (None, Some(computer)) => match Zone::between(computer, utc) {
                Some(zone) => (zone, format!("zone {zone} by the clock of the computer")),
                None => (
                    Zone::UTC,
                    String::from("the clock of the computer is too far off to tell the zone by, so UTC is shown"),
                ),
            },
            (None, None) => (
                Zone::UTC,
                String::from("the computer has no clock to tell the zone by, so UTC is shown"),
            ),
        };
        *CORRECTION.lock() = Some(Correction {
            utc_ms,
            at_ms: now_us / 1000,
            zone,
            server,
        });
        self.time.failed = false;
        self.time.told = false;
        let date = Date::from_seconds(utc).map_or(String::from("a date out of range"), |date| date.to_string());
        log_ok!("Set the clock from the network ({server}: {date} UTC; {how})");
    }

    /// What is due about the time.
    pub(super) fn clock_turn(&mut self, now_ms: u64) {
        if self.time.restart {
            self.time.restart = false;
            self.clock_abandon();
            self.time.failed = false;
            self.time.told = false;
            // The zone that was chosen shows at once, and not only when the
            // server has answered again.
            if let Some(zone) = self.settings.zone
                && let Some(correction) = CORRECTION.lock().as_mut()
            {
                correction.zone = zone;
            }
            if !self.settings.time_from_network {
                if forget() {
                    log_info!("The time from the network is switched off; the clock of the computer is used again");
                }
                return;
            }
            self.time.stage = Stage::Rest { next_ms: now_ms };
        }
        if !self.settings.time_from_network || !self.link.up {
            return;
        }
        let Some(lease) = &self.lease else {
            return;
        };
        let stage = core::mem::replace(&mut self.time.stage, Stage::Rest { next_ms: u64::MAX });
        self.time.stage = match stage {
            Stage::Rest { next_ms } if now_ms < next_ms => Stage::Rest { next_ms },
            Stage::Rest { .. } => {
                let named = self.settings.time_server.clone();
                let from_dhcp = lease.time_servers.first().copied();
                let has_name_server = !lease.dns.is_empty();
                let name = match (&named, from_dhcp) {
                    (Some(name), _) => name.clone(),
                    (None, Some(server)) => server.to_string(),
                    (None, None) => String::from(DEFAULT_TIME_SERVER),
                };
                if let Some(server) = Ipv4::parse(&name) {
                    self.clock_ask(server, name, 1, now_ms)
                } else if !has_name_server {
                    self.clock_failed(now_ms, &format!("there is no name server to ask for {name}"))
                } else {
                    let socket = self.sockets.get_mut::<dns::Socket>(self.dns);
                    match socket.start_query(self.iface.context(), &name, DnsQueryType::A) {
                        Ok(query) => Stage::Naming {
                            query,
                            since_ms: now_ms,
                            name,
                        },
                        Err(_) => self.clock_failed(now_ms, &format!("{name} cannot be asked for")),
                    }
                }
            }
            Stage::Naming { query, since_ms, name } => {
                match self.sockets.get_mut::<dns::Socket>(self.dns).get_query_result(query) {
                    Ok(addresses) => match addresses.first() {
                        Some(&server) => self.clock_ask(v4_of(server), name, 1, now_ms),
                        None => self.clock_failed(now_ms, &format!("the name servers know no address of {name}")),
                    },
                    Err(GetQueryResultError::Pending) if now_ms.saturating_sub(since_ms) < NAME_MS => Stage::Naming {
                        query,
                        since_ms,
                        name,
                    },
                    Err(GetQueryResultError::Pending) => {
                        self.sockets.get_mut::<dns::Socket>(self.dns).cancel_query(query);
                        self.clock_failed(now_ms, &format!("no name server answered for {name}"))
                    }
                    Err(GetQueryResultError::Failed) => {
                        self.clock_failed(now_ms, &format!("the name servers do not know {name}"))
                    }
                }
            }
            Stage::Asking {
                socket,
                server,
                name,
                mark,
                sent_us,
                tries,
            } => {
                let mut packet = [0u8; 128];
                let mut answer = None;
                let from = IpAddress::Ipv4(Ipv4Addr::from(server.0));
                let waiting = self.sockets.get_mut::<udp::Socket>(socket);
                while let Ok((length, sender)) = waiting.recv_slice(&mut packet) {
                    if sender.endpoint.addr == from
                        && sender.endpoint.port == sntp::PORT
                        && let Ok(read) = sntp::read_answer(&packet[..length], mark)
                    {
                        answer = Some(read);
                        break;
                    }
                }
                if let Some(answer) = answer {
                    self.sockets.remove(socket);
                    self.clock_set(answer, server, sent_us);
                    Stage::Rest {
                        next_ms: now_ms + AGAIN_MS,
                    }
                } else if micros().saturating_sub(sent_us) < ANSWER_US {
                    Stage::Asking {
                        socket,
                        server,
                        name,
                        mark,
                        sent_us,
                        tries,
                    }
                } else {
                    self.sockets.remove(socket);
                    if tries < TRIES {
                        self.clock_ask(server, name, tries + 1, now_ms)
                    } else if name == server.to_string() {
                        self.clock_failed(now_ms, &format!("no answer from {name}"))
                    } else {
                        self.clock_failed(now_ms, &format!("no answer from {name} ({server})"))
                    }
                }
            }
        };
    }
}
