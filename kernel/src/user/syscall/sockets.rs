//! Calls 112 to 127: sockets, which are looked after in [`crate::user::net`].

use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
use crate::user::access::unused;
use crate::user::{Process, net};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::SOCKET_OPEN => net::open(process, a[0]),
        call::SOCKET_BIND => net::bind(process, a[0], a[1]),
        call::SOCKET_CONNECT => net::connect(process, a[0], a[1], a[2], a[3]),
        call::SOCKET_LISTEN => net::listen(process, a[0], a[1]),
        call::SOCKET_ACCEPT => net::accept(process, a[0], a[1], a[2]),
        call::SOCKET_SEND => net::send(process, a[0], a[1], a[2], a[3], a[4], a[5]),
        call::SOCKET_RECEIVE => net::receive(process, a[0], a[1], a[2], a[3], a[4]),
        call::SOCKET_CLOSE => net::close(process, a[0]),
        call::SOCKET_FLUSH => unused(&a[2..]).and_then(|()| net::flush(process, a[0], a[1])),
        _ => Err(Error::BadCall),
    };
    result.into()
}
