//! Names: asks the name servers which addresses a name stands for.
//!
//! `smoltcp` asks the first name server, again and again for ten seconds,
//! and then the next one. It says "failed" both when a server answered
//! that there is no such name and when it has run out of servers. The two
//! are told apart here by the time it took.

use alloc::vec;
use alloc::vec::Vec;

use duffos_abi::Error;
use duffos_net::Ipv4;
use duffos_net::addr::name_ok;
use smoltcp::socket::dns::{self, GetQueryResultError, QueryHandle, StartQueryError};
use smoltcp::wire::{DnsQueryType, IpAddress};

use super::{WAITERS, kick, millis, with};
use crate::task;

/// The longest a name is waited for, whatever the asker says.
pub const MAX_WAIT_MS: u64 = 25_000;
/// How long `smoltcp` asks one server before it turns to the next.
const SERVER_MS: u64 = 10_000;
/// A step of the wait.
const STEP_MS: u64 = 20;

pub(super) fn v4_of(address: IpAddress) -> Ipv4 {
    match address {
        IpAddress::Ipv4(address) => Ipv4(address.octets()),
    }
}

/// The addresses of a name. A text that is an address is answered without
/// asking anybody. `stop` says when the asker is being ended.
pub fn resolve(name: &str, timeout_ms: u64, stop: &dyn Fn() -> bool) -> Result<Vec<Ipv4>, Error> {
    if let Some(address) = Ipv4::parse(name) {
        return Ok(vec![address]);
    }
    if !name_ok(name) {
        return Err(Error::BadArgument);
    }
    let start = millis();
    let end = start + timeout_ms.min(MAX_WAIT_MS);
    let mut query: Option<(QueryHandle, u64)> = None;
    loop {
        WAITERS.enter();
        let now = millis();
        let step = with(|net| -> Result<Option<Vec<Ipv4>>, Error> {
            let servers = match &net.lease {
                Some(lease) if net.link.up => lease.dns.len() as u64,
                _ => return Err(Error::NoNetwork),
            };
            if servers == 0 {
                return Err(Error::NoNameServer);
            }
            let socket = net.sockets.get_mut::<dns::Socket>(net.dns);
            let Some((handle, since)) = query else {
                match socket.start_query(net.iface.context(), name, DnsQueryType::A) {
                    Ok(handle) => query = Some((handle, now)),
                    // Others are asking; a place comes free when one of
                    // them has its answer.
                    Err(StartQueryError::NoFreeSlot) => {}
                    Err(StartQueryError::InvalidName | StartQueryError::NameTooLong) => return Err(Error::BadArgument),
                }
                return Ok(None);
            };
            match socket.get_query_result(handle) {
                Ok(addresses) => {
                    query = None;
                    Ok(Some(addresses.into_iter().map(v4_of).collect()))
                }
                Err(GetQueryResultError::Pending) => Ok(None),
                Err(GetQueryResultError::Failed) => {
                    query = None;
                    // Every server was asked for its full time: nobody
                    // answered. Sooner than that, one of them said no.
                    if now.saturating_sub(since) + 500 >= servers * SERVER_MS {
                        Err(Error::TimedOut)
                    } else {
                        Err(Error::NameNotKnown)
                    }
                }
            }
        });
        let ended = match step {
            None => Some(Err(Error::NoNetwork)),
            Some(Err(error)) => Some(Err(error)),
            Some(Ok(Some(addresses))) => Some(Ok(addresses)),
            Some(Ok(None)) if stop() => Some(Err(Error::Interrupted)),
            Some(Ok(None)) if now >= end => Some(Err(Error::TimedOut)),
            Some(Ok(None)) => None,
        };
        if let Some(result) = ended {
            // A question that is still open is taken back.
            if let Some((handle, _)) = query {
                with(|net| net.sockets.get_mut::<dns::Socket>(net.dns).cancel_query(handle));
            }
            WAITERS.leave();
            return result;
        }
        if query.is_some_and(|(_, since)| since == now) {
            // Just asked: the question has to get out.
            kick();
        }
        task::wait_timeout(STEP_MS);
    }
}
