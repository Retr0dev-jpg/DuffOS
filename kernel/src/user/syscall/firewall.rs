//! Calls 256 to 271: the network where addresses have sixteen bytes, and the firewall. What is asked of them is answered
//! in [`crate::user::net`].

use alloc::sync::Arc;

use duffos_abi::call;

use super::{Outcome, not_built};
use crate::user::{Process, net};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::NET_INFO6 => net::info6(process, a[0], a[1]),
        call::NET_RESOLVE_ALL => net::resolve_all(process, a[0], a[1], a[2], a[3], a[4], a[5]),
        call::FIREWALL_LIST => net::firewall_list(process, a[0], a[1], a[2]),
        call::FIREWALL_CONTROL => net::firewall_control(process, a[0], a[1]),
        _ => return not_built(),
    };
    result.into()
}
