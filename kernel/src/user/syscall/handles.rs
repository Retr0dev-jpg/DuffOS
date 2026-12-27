//! Calls 176 to 191: what a program has open, and waiting for it. The work is done in
//! [`crate::user::files`] and [`crate::user::poll`].

use alloc::sync::Arc;

use duffos_abi::{Error, call};

use super::Outcome;
use crate::user::access::{path_in, unused};
use crate::user::{Process, files, poll};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FILE_OPEN => unused(&a[3..]).and_then(|()| {
            let path = path_in(process, a[0], a[1])?;
            files::open(process, &path, a[2])
        }),
        call::HANDLE_READ => unused(&a[5..]).and_then(|()| files::read(process, a[0], [a[1], a[2]], a[3], a[4])),
        call::HANDLE_WRITE => unused(&a[5..]).and_then(|()| files::write(process, a[0], [a[1], a[2]], a[3], a[4])),
        call::HANDLE_SEEK => unused(&a[3..]).and_then(|()| files::seek(process, a[0], a[1], a[2])),
        call::HANDLE_STATE => unused(&a[3..]).and_then(|()| files::state(process, a[0], a[1], a[2])),
        call::HANDLE_SIZE => unused(&a[2..]).and_then(|()| files::set_size(process, a[0], a[1])),
        call::HANDLE_SYNC => unused(&a[1..]).and_then(|()| files::sync(process, a[0])),
        call::HANDLE_LOCK => unused(&a[4..]).and_then(|()| files::lock(process, a[0], a[1], a[2], a[3])),
        call::HANDLE_COPY => unused(&a[2..]).and_then(|()| files::copy(process, a[0], a[1])),
        call::HANDLE_CLOSE => unused(&a[1..]).and_then(|()| files::close(process, a[0])),
        call::PIPE => unused(&a[2..]).and_then(|()| files::pipe(process, a[0], a[1])),
        call::POLL => unused(&a[3..]).and_then(|()| poll::poll(process, a[0], a[1], a[2])),
        _ => Err(Error::BadCall),
    };
    result.into()
}
