//! Devices on the USB, for the programs that know what to do with one: which there are, taking an
//! interface, and talking to it.
//!
//! The drivers and the interfaces that programs have are in [`crate::drivers::usb::programs`].
//! Here is which program has which, and what it may.
//!
//! A program has an interface for itself. It goes back when the program says so, and at
//! the latest when it ends, however it ends ([`closed`]). A call that waits for a device is over
//! soon after nobody wants the program to go on ([`stopped`]), so neither the
//! end of a program nor that of the system waits for a device that does not answer.
//!
//! What the user takes back holds at once: every call that has a device do something looks whether
//! the program still may ([`still_allowed`]). A camera is told to stop then.
//!
//! The log says which program has had a camera and when. What it has seen is nobody's business, not
//! even how much it was.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_abi::Error;
use duffos_abi::usb::{MAX_BYTES, MAX_OPEN};
use duffos_guard::asks::Word;
use duffos_kcore::usb::{Setup, class};
use duffos_kcore::xhci::completion;
use duffos_lang::tf;

use super::Process;
use super::access::{check, copy_in, copy_out, length, records_out};
use super::net::stopped;
use crate::arch::cpu;
use crate::drivers::usb::programs::{self, Failure, Taken, Transfer, UsbError};
use crate::klog::log_info;
use crate::rights;
use crate::sync::Mutex;

/// One line of the list of what programs have.
struct Entry {
    /// The number the program knows it by. Nothing else ever had it.
    handle: u64,
    program: u32,
    taken: Arc<Taken>,
}

/// The interfaces that programs have. The lock is let go of before a device is asked for anything.
static OPEN: Mutex<Vec<Entry>> = Mutex::new("usb-handles", Vec::new());
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

/// The most bytes of packets that [`stream`] hands over at once: more than the largest packet there
/// is.
const PACKETS_BYTES: usize = 64 * 1024;

/// What a program has to be allowed for an interface of this class.
///
/// Whatever goes to a device this way goes round everything the system knows about it. So what the user
/// is asked is not whether he lets the program use USB, but what the device can do.
fn word_for(code: u8) -> Word {
    match code {
        class::PRINTER => Word::Printer,
        class::VIDEO => Word::Camera,
        _ => Word::Usb,
    }
}

/// Fails unless the program may take this interface of this device. The user is asked if he has not
/// been yet, but not for a device that is not there.
fn allowed(process: &Process, device: u32, interface: u8) -> Result<(), Error> {
    let code = programs::class_of(device, interface).map_err(|failure| failed(process, failure))?;
    rights::permission(process, word_for(code))
}

/// Fails unless the program still may use what it has. A camera is told to stop then. The user
/// is not asked again in the middle of it, but when the program takes the interface the next time.
fn still_allowed(process: &Process, taken: &Taken) -> Result<(), Error> {
    let allowed = rights::still(process, word_for(taken.class()));
    if allowed.is_err() && taken.class() == class::VIDEO {
        taken.silence();
    }
    allowed
}

/// The error for the program. What the controller said about a transfer that failed goes with it,
/// for [`duffos_abi::call::ERROR_DETAIL`].
fn failed(process: &Process, failure: Failure) -> Error {
    match failure {
        Failure::Unknown => Error::NoSuchDevice,
        Failure::InUse => {
            // Nobody says who has it, and the words of an earlier error must not be taken for that.
            process.set_detail(format_args!(""));
            Error::InUse
        }
        Failure::NoSuchThing => Error::BadArgument,
        Failure::NotAllowed => Error::NotAllowed,
        Failure::Usb(error) => match error {
            UsbError::Removed | UsbError::Controller => Error::DeviceGone,
            UsbError::Timeout => Error::TimedOut,
            UsbError::CalledOff => Error::Interrupted,
            UsbError::Bandwidth => Error::NoBandwidth,
            UsbError::OutOfMemory => Error::NoMemory,
            UsbError::Transfer(code) | UsbError::Command(code) => {
                process.set_detail(format_args!("{}", tf!("the transfer failed ({reason})", reason = completion::name(code))));
                Error::DeviceRefused
            }
            UsbError::Stall | UsbError::Endpoint | UsbError::Misuse => Error::DeviceRefused,
        },
    }
}

/// The interfaces of the devices that are there. Anybody may know.
pub(super) fn list(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let records = programs::list().map_err(|_| Error::NoMemory)?;
    records_out(process, &records, buffer, buffer_len)
}

pub(super) fn open(process: &Process, device: u64, interface: u64) -> Result<u64, Error> {
    let device = u32::try_from(device).map_err(|_| Error::NoSuchDevice)?;
    let interface = u8::try_from(interface).map_err(|_| Error::NoSuchDevice)?;
    allowed(process, device, interface)?;
    let is_full = |open: &[Entry]| open.iter().filter(|entry| entry.program == process.id()).count() >= MAX_OPEN;
    if is_full(&OPEN.lock()) {
        return Err(Error::TooManyOpen);
    }
    let taken = programs::take(device, interface, process.id(), process.name(), &|| stopped(process))
        .map_err(|failure| failed(process, failure))?;
    let taken = Arc::new(taken);
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    let kept = {
        let mut open = OPEN.lock();
        // Another thread may have been faster.
        if is_full(&open) {
            Err(Error::TooManyOpen)
        } else if open.try_reserve(1).is_err() {
            Err(Error::NoMemory)
        } else {
            open.push(Entry { handle, program: process.id(), taken: taken.clone() });
            Ok(())
        }
    };
    if let Err(error) = kept {
        taken.give_back();
        return Err(error);
    }
    let (name, program, info) = (process.name(), process.id(), taken.info());
    if taken.class() == class::VIDEO {
        log_info!("{name} (program {program}) has opened the camera on USB port {}: {}", info.place, info.label());
    } else {
        log_info!("{name} (program {program}) uses interface {interface} of the USB device on port {}: {}", info.place, info.label());
    }
    Ok(handle)
}

/// What the program has under this handle.
fn taken(process: &Process, handle: u64) -> Result<Arc<Taken>, Error> {
    let open = OPEN.lock();
    let entry = open.iter().find(|entry| entry.handle == handle && entry.program == process.id()).ok_or(Error::BadHandle)?;
    cpu::speculation_barrier();
    Ok(entry.taken.clone())
}

pub(super) fn close(process: &Process, handle: u64) -> Result<u64, Error> {
    let entry = {
        let mut open = OPEN.lock();
        let place = open.iter().position(|entry| entry.handle == handle && entry.program == process.id());
        let place = place.ok_or(Error::BadHandle)?;
        cpu::speculation_barrier();
        open.swap_remove(place)
    };
    give_back(process, entry);
    Ok(0)
}

/// Makes an interface free, and says so in the log.
fn give_back(process: &Process, entry: Entry) {
    let (interface, place) = (entry.taken.interface(), entry.taken.info().place);
    let (sent, received) = entry.taken.moved();
    let is_camera = entry.taken.class() == class::VIDEO;
    entry.taken.give_back();
    if is_camera {
        log_info!("{} (program {}) has let go of the camera on USB port {place}", process.name(), process.id());
        return;
    }
    log_info!(
        "{} (program {}) has given back interface {interface} of the USB device on port {place} ({sent} bytes sent, {received} received)",
        process.name(),
        process.id()
    );
}

/// Takes back what a program had that has ended.
pub(super) fn closed(process: &Process) {
    let own: Vec<Entry> = OPEN.lock().extract_if(.., |entry| entry.program == process.id()).collect();
    for entry in own {
        give_back(process, entry);
    }
}

pub(super) fn descriptors(process: &Process, handle: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let taken = taken(process, handle)?;
    let configuration = taken.configuration().map_err(|failure| failed(process, failure))?;
    if configuration.len() as u64 <= buffer_len {
        copy_out(process, buffer, configuration)?;
    }
    Ok(configuration.len() as u64)
}

pub(super) fn setting(process: &Process, handle: u64, setting: u64) -> Result<u64, Error> {
    let taken = taken(process, handle)?;
    still_allowed(process, &taken)?;
    let setting = u8::try_from(setting).map_err(|_| Error::BadArgument)?;
    taken.choose(setting, &|| stopped(process)).map_err(|failure| failed(process, failure))?;
    Ok(0)
}

pub(super) fn control(process: &Process, [handle, setup, buffer, bytes, milliseconds, ..]: [u64; 6]) -> Result<u64, Error> {
    let taken = taken(process, handle)?;
    still_allowed(process, &taken)?;
    let setup = Setup::from_u64(setup);
    let wanted = setup.length as usize;
    if length(bytes)? < wanted {
        return Err(Error::BadArgument);
    }
    let stop = || stopped(process);
    let mut data = room(wanted)?;
    let done = if setup.is_in() {
        // Before the device is asked: what it says may be gone after that.
        check(process, buffer, wanted, true)?;
        taken.control(setup, &[], &mut data, milliseconds, &stop)
    } else {
        copy_in(process, buffer, &mut data)?;
        taken.control(setup, &data, &mut [], milliseconds, &stop)
    };
    let done = done.map_err(|failure| failed(process, failure))?;
    if setup.is_in() {
        copy_out(process, buffer, &data[..done.min(wanted)])?;
    }
    Ok(done as u64)
}

/// Room for so many bytes on their way.
fn room(bytes: usize) -> Result<Vec<u8>, Error> {
    let mut room = Vec::new();
    room.try_reserve_exact(bytes).map_err(|_| Error::NoMemory)?;
    room.resize(bytes, 0);
    Ok(room)
}

pub(super) fn transfer(process: &Process, [handle, endpoint, buffer, bytes, milliseconds, ..]: [u64; 6]) -> Result<u64, Error> {
    let taken = taken(process, handle)?;
    still_allowed(process, &taken)?;
    let endpoint = u8::try_from(endpoint).map_err(|_| Error::BadArgument)?;
    let bytes = length(bytes)?;
    if bytes > MAX_BYTES {
        return Err(Error::BadArgument);
    }
    let is_in = endpoint & 0x80 != 0;
    // All of it, before the first byte is moved.
    check(process, buffer, bytes, is_in)?;
    let done = taken.transfer(endpoint, milliseconds, &|| stopped(process), |transfer| {
        if is_in { receive(process, transfer, buffer, bytes) } else { send(process, transfer, buffer, bytes) }
    });
    Ok(done.map_err(|failure| failed(process, failure))?? as u64)
}

/// Whether a piece has ended because nobody waits any longer. If something was moved before,
/// that is what counts.
fn is_only_over(error: UsbError) -> bool {
    matches!(error, UsbError::Timeout | UsbError::CalledOff)
}

fn send(process: &Process, transfer: &Transfer, buffer: u64, bytes: usize) -> Result<usize, Error> {
    let mut room = room(bytes.min(transfer.piece_bytes()))?;
    let mut done = 0;
    loop {
        let piece = &mut room[..(bytes - done).min(transfer.piece_bytes())];
        copy_in(process, buffer + done as u64, piece)?;
        match transfer.send(piece) {
            Ok(moved) => done += moved,
            Err(error) if done > 0 && is_only_over(error) => return Ok(done),
            Err(error) => return Err(failed(process, error.into())),
        }
        // No bytes at all are a packet as well. Of a piece that was not taken whole the rest is
        // not sent: the time is over.
        if done == bytes || !done.is_multiple_of(transfer.piece_bytes()) {
            return Ok(done);
        }
    }
}

fn receive(process: &Process, transfer: &Transfer, buffer: u64, bytes: usize) -> Result<usize, Error> {
    if bytes == 0 || !bytes.is_multiple_of(transfer.packet_bytes()) {
        // The device may send a whole packet, and there would be no place for the rest of it.
        return Err(Error::BadArgument);
    }
    let mut room = room(bytes.min(transfer.piece_bytes()))?;
    let mut done = 0;
    loop {
        let piece = &mut room[..(bytes - done).min(transfer.piece_bytes())];
        let moved = match transfer.receive(piece) {
            Ok(moved) => moved,
            Err(error) if done > 0 && is_only_over(error) => return Ok(done),
            Err(error) => return Err(failed(process, error.into())),
        };
        copy_out(process, buffer + done as u64, &piece[..moved])?;
        done += moved;
        if done == bytes || moved < piece.len() {
            return Ok(done);
        }
    }
}

/// Waits for what a device sends at a steady pace, and hands over what there is.
pub(super) fn stream(process: &Process, [handle, endpoint, buffer, bytes, milliseconds, ..]: [u64; 6]) -> Result<u64, Error> {
    let taken = taken(process, handle)?;
    still_allowed(process, &taken)?;
    let endpoint = u8::try_from(endpoint).map_err(|_| Error::BadArgument)?;
    let bytes = length(bytes)?.min(PACKETS_BYTES);
    // Before anything is taken that could not be handed over then.
    check(process, buffer, bytes, true)?;
    let mut room = room(bytes)?;
    let done = taken.receive_packets(endpoint, &mut room, milliseconds, &|| stopped(process));
    let done = done.map_err(|failure| failed(process, failure))?;
    copy_out(process, buffer, &room[..done])?;
    Ok(done as u64)
}
