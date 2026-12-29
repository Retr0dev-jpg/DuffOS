//! Calls 256 to 271: the network where addresses have sixteen bytes, and the firewall. What is asked of them is answered
//! in [`crate::user::net`].

use alloc::sync::Arc;

use duffos_abi::call;

use super::{Outcome, not_built};
use crate::user::access::unused;
use crate::user::{Process, net};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::NET_INFO6 => net::info6(process, a[0], a[1]),
        call::NET_RESOLVE_ALL => net::resolve_all(process, a[0], a[1], a[2], a[3], a[4], a[5]),
        call::NET_PING_TO => unused(&a[4..]).and_then(|()| net::ping_to(process, a[0], a[1], a[2], a[3])),
        call::NET_PEERS => unused(&a[3..]).and_then(|()| net::peers(process, a[0], a[1], a[2])),
        call::SOCKET_CONNECT_TO => unused(&a[4..]).and_then(|()| net::connect_to(process, a[0], a[1], a[2], a[3])),
        call::SOCKET_ACCEPT_FROM => unused(&a[3..]).and_then(|()| net::accept_from(process, a[0], a[1], a[2])),
        call::SOCKET_SEND_TO => unused(&a[5..]).and_then(|()| net::send_to(process, a[0], a[1], a[2], a[3], a[4])),
        call::SOCKET_RECEIVE_FROM => unused(&a[5..]).and_then(|()| net::receive_from(process, a[0], a[1], a[2], a[3], a[4])),
        call::FIREWALL_LIST => net::firewall_list(process, a[0], a[1], a[2]),
        call::FIREWALL_CONTROL => net::firewall_control(process, a[0], a[1]),
        _ => return not_built(),
    };
    result.into()
}
