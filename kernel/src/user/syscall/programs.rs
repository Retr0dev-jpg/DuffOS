//! Calls 32 to 47: the programs a program starts, reads from, waits for and
//! ends.

use alloc::sync::Arc;
use core::fmt::Write;

use duffos_abi::{Error, ExitInfo, call, ended};
use duffos_lang::shown;

use super::Outcome;
use crate::apps::WindowError;
use crate::arch::cpu;
use crate::user::access::{bytes_in, check, copy_out, length, path_in};
use crate::rights;
use crate::user::{self, Child, Ended, Process, loader};
use crate::util::FixedString;

/// Programs a program can have started and not let go of.
const MAX_CHILDREN: usize = 8;
/// How long a program that waits for another one to end then waits for the
/// memory of that one to be given back, in milliseconds.
const FREED_WAIT_MS: u64 = 5000;
/// The room an [`ExitInfo`] has for the reason why a program was ended.
const REASON_BYTES: usize = 160;

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::SPAWN => spawn(process, a[0], a[1], a[2], a[3], a[4]),
        call::WAIT => wait(process, a[0], a[1], a[2]),
        call::OUTPUT_READ => output_read(process, a[0], a[1], a[2], a[3]),
        call::KILL => kill(process, a[0]),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// Why a program does not start is more than a code can say: the whole
/// sentence is kept for the program to ask for.
fn refused(process: &Process, error: &user::StartError) -> Error {
    process.set_detail(format_args!("{}", shown(error)));
    error.to_abi()
}

fn spawn(process: &Process, path: u64, path_len: u64, arguments: u64, arguments_len: u64, flags: u64) -> Result<u64, Error> {
    use duffos_abi::{SPAWN_CAPTURE, SPAWN_DETACHED};
    // A program that is let go of has nobody to read what it writes.
    if flags & !(SPAWN_CAPTURE | SPAWN_DETACHED) != 0 || flags == SPAWN_CAPTURE | SPAWN_DETACHED {
        return Err(Error::BadArgument);
    }
    // Nothing from an earlier call is to be taken for the reason of this one.
    process.set_detail(format_args!(""));
    let path = path_in(process, path, path_len)?;
    let arguments = bytes_in(process, arguments, arguments_len, loader::MAX_ARGUMENT_BYTES)?;
    // Under whatever name it was asked for, it is the program it is.
    let path = rights::with_files(process, |judge| judge.start(&path, &arguments))?;
    let _turn = process.turn_at_long_data()?;
    if flags & SPAWN_DETACHED != 0 {
        return match user::start(&path, &arguments, false, &process.folder()) {
            // Letting go of the hold on it is all it takes.
            Ok(child) => Ok(child.id() as u64),
            // A program with one window at most, which is open: it was
            // brought to the front, and that is what was wanted.
            Err(user::StartError::Window(WindowError::AlreadyOpen(_))) => Ok(0),
            Err(error) => Err(refused(process, &error)),
        };
    }
    // The new program starts in the folder this one is in.
    let capture = flags & SPAWN_CAPTURE != 0;
    hold(process, || user::start(&path, &arguments, capture, &process.folder()))
}

/// Starts a program that `process` holds from then on, until it has waited for its end. Answers the number of
/// it. If it does not start, the whole sentence that says why is kept for `process` to ask for.
pub(in crate::user) fn hold(process: &Process, start: impl FnOnce() -> Result<Child, user::StartError>) -> Result<u64, Error> {
    {
        // The place is taken before the program is started, which takes a while: other
        // threads may start some meanwhile.
        let mut children = process.children.lock();
        let more = children.starting + 1;
        if children.held.len() + more > MAX_CHILDREN {
            return Err(Error::TooManyPrograms);
        }
        children.held.try_reserve(more).map_err(|_| Error::NoMemory)?;
        children.starting = more;
    }
    let started = start();
    let mut children = process.children.lock();
    children.starting -= 1;
    match started {
        Ok(child) => {
            let id = child.id();
            children.held.push(child);
            Ok(id as u64)
        }
        Err(error) => {
            drop(children);
            Err(refused(process, &error))
        }
    }
}

/// The program with the number `id`, if this program started it and has
/// not let go of it.
fn child_of(process: &Process, id: u64) -> Result<Arc<Process>, Error> {
    let children = process.children.lock();
    let child = children.held.iter().find(|child| child.id() as u64 == id).ok_or(Error::NoSuchProgram)?;
    cpu::speculation_barrier();
    Ok(child.process())
}

fn wait(process: &Process, id: u64, milliseconds: u64, info: u64) -> Result<u64, Error> {
    let child = child_of(process, id)?;
    if info != 0 {
        check(process, info, core::mem::size_of::<ExitInfo>(), true)?;
    }
    let how = child.wait_ended(milliseconds, &|| process.is_killed())?;
    // The answer comes when the memory of the program is back, which the
    // kernel's own task sees to at once: whoever looks next finds the
    // system as it was before the program ran.
    let _ = child.wait_gone(FREED_WAIT_MS, &|| process.is_killed());
    if info != 0 {
        let mut record = ExitInfo {
            kind: ended::EXITED,
            code: 0,
            reason_len: 0,
            reserved: 0,
            reason: [0; REASON_BYTES],
        };
        match how {
            Ended::Exited(code) => record.code = code,
            Ended::Killed => record.kind = ended::KILLED,
            Ended::Faulted(fault) => {
                record.kind = ended::FAULTED;
                // For the program to show, as it does what it says itself.
                let mut reason = FixedString::<REASON_BYTES>::new();
                let _ = write!(reason, "{}", shown(&fault));
                let text = reason.as_str().as_bytes();
                record.reason[..text.len()].copy_from_slice(text);
                record.reason_len = text.len() as u32;
            }
        }
        copy_out(process, info, duffos_abi::bytes_of(&record))?;
    }
    // With the answer given, the program lets go of the one it waited for.
    let released: Option<Child> = {
        let children = &mut process.children.lock().held;
        children.iter().position(|other| other.id() as u64 == id).map(|index| children.remove(index))
    };
    drop(released);
    Ok(0)
}

fn output_read(process: &Process, id: u64, buffer: u64, buffer_len: u64, milliseconds: u64) -> Result<u64, Error> {
    let child = child_of(process, id)?;
    let mut piece = [0u8; 1024];
    let wanted = length(buffer_len)?.min(piece.len());
    check(process, buffer, wanted, true)?;
    let count = child.read_output(&mut piece[..wanted], milliseconds, &|| process.is_killed())?;
    copy_out(process, buffer, &piece[..count])?;
    Ok(count as u64)
}

fn kill(process: &Process, id: u64) -> Result<u64, Error> {
    if let Ok(child) = child_of(process, id) {
        child.kill();
        return Ok(0);
    }
    // Programs of the system may end any program.
    let id = u32::try_from(id).map_err(|_| Error::NoSuchProgram)?;
    if process.is_system() && user::end_program(id) { Ok(0) } else { Err(Error::NoSuchProgram) }
}
