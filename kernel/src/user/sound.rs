//! Sound, as programs reach it.
//!
//! The calls here check what a program passed and copy frames out of its memory; the
//! work is done by [`crate::audio`]. A program waits here for room in the queue of its
//! stream, or until all of it was heard. Such a wait ends early, with
//! [`Error::Interrupted`], when the program is being ended or its user wants it to stop.
//!
//! Every program may play. Which other programs do is told only to those of the system.

use alloc::vec::Vec;

use duffos_abi::{Error, SoundRecord, sound as abi};
use duffos_audio::Frame;

use super::Process;
use super::access::{check, copy_in, length, record_out, records_out, unused};
use super::net::stopped;
use super::process::wait_for;
use crate::audio::{self, Stream};
use crate::room;
use crate::settings;

/// What is copied out of the memory of a program at once. It lies on the stack twice.
const PIECE_BYTES: usize = 2 * 1024;

pub(super) fn open(process: &Process, kind: u64, rest: u64) -> Result<u64, Error> {
    unused(&[rest])?;
    match kind {
        abi::PLAY => audio::open(process),
        // No driver has a device that records.
        abi::RECORD => Err(Error::NoSuchDevice),
        _ => Err(Error::BadArgument),
    }
}

pub(super) fn write(process: &Process, number: u64, data: u64, bytes: u64, timeout_ms: u64) -> Result<u64, Error> {
    let stream = audio::find(process, number)?;
    let bytes = length(bytes)?;
    if !bytes.is_multiple_of(abi::FRAME_BYTES) {
        return Err(Error::BadArgument);
    }
    check(process, data, bytes, false)?;
    let wanted = bytes / abi::FRAME_BYTES;
    if wanted == 0 {
        return Ok(0);
    }
    let mut piece = [0; PIECE_BYTES];
    let mut taken = 0;
    // If another thread of the program has taken all the room that there was, the next is
    // waited for: that nothing was taken is no answer.
    while taken == 0 {
        let room = match wait_for(&stream.writers, timeout_ms, &|| stopped(process), || stream.room_for(wanted, false)) {
            // Little room is better than none when the time is over.
            Err(Error::TimedOut) => stream.room_for(wanted, true).ok_or(Error::TimedOut)?,
            room => room?,
        };
        while taken < room {
            let frames = (room - taken).min(PIECE_BYTES / abi::FRAME_BYTES);
            let piece = &mut piece[..frames * abi::FRAME_BYTES];
            copy_in(process, data + (taken * abi::FRAME_BYTES) as u64, piece)?;
            let written = write_piece(&stream, piece);
            taken += written;
            if written < frames {
                break;
            }
        }
    }
    audio::wake();
    Ok((taken * abi::FRAME_BYTES) as u64)
}

/// Puts the frames that are in these bytes into the queue, and says how many it took.
fn write_piece(stream: &Stream, bytes: &[u8]) -> usize {
    let mut frames: [Frame; PIECE_BYTES / abi::FRAME_BYTES] = [duffos_audio::SILENCE; _];
    let (whole, _) = bytes.as_chunks::<{ abi::FRAME_BYTES }>();
    for (frame, &[a, b, c, d]) in frames.iter_mut().zip(whole) {
        *frame = [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])];
    }
    stream.write(&frames[..whole.len()])
}

pub(super) fn control(process: &Process, number: u64, what: u64, value: u64) -> Result<u64, Error> {
    let stream = audio::find(process, number)?;
    match what {
        abi::PAUSE | abi::GO_ON | abi::THROW_AWAY => unused(&[value])?,
        _ => {}
    }
    match what {
        abi::PAUSE => stream.pause(),
        abi::GO_ON => stream.go_on(),
        abi::THROW_AWAY => stream.throw_away(),
        abi::LEVEL => {
            let percent = u8::try_from(value).ok().filter(|&percent| percent <= 100).ok_or(Error::BadArgument)?;
            stream.set_level(percent);
        }
        abi::FINISH => {
            stream.end();
            audio::wake();
            wait_for(&stream.listeners, value, &|| stopped(process), || stream.is_over().then_some(()))?;
        }
        _ => return Err(Error::BadArgument),
    }
    audio::wake();
    Ok(0)
}

pub(super) fn state(process: &Process, number: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let mut state = audio::find(process, number)?.state();
    if !audio::is_heard() {
        state.flags |= abi::NOT_HEARD;
    }
    record_out(process, &state, buffer, buffer_len)
}

pub(super) fn list(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let mut records = Vec::new();
    let sound = settings::get().sound;
    for device in audio::devices() {
        let mut record = SoundRecord::empty();
        record.kind = abi::OUTPUT;
        for (is_so, flag) in [
            (device.is_in_use, abi::IN_USE),
            (device.is_headphones, abi::HEADPHONES),
            (device.is_empty, abi::EMPTY),
            (sound.muted || sound.level(device.is_headphones) == 0, abi::SILENT),
        ] {
            record.flags |= if is_so { flag } else { 0 };
        }
        record.set_name(&device.name);
        room::push(&mut records, record).map_err(|_| Error::NoMemory)?;
    }
    // What the system plays itself is nobody's.
    for stream in audio::all().into_iter().filter(|stream| stream.program != 0) {
        if stream.program != process.id() && !process.is_system() {
            continue;
        }
        let mut record = SoundRecord::empty();
        record.kind = abi::STREAM;
        record.program = stream.program;
        record.level = stream.level().into();
        record.flags = if stream.is_paused() { abi::PAUSED } else { 0 };
        record.set_name(&stream.name);
        room::push(&mut records, record).map_err(|_| Error::NoMemory)?;
    }
    records_out(process, &records, buffer, buffer_len)
}

pub(super) fn close(process: &Process, number: u64) -> Result<u64, Error> {
    audio::close(process, number)?;
    Ok(0)
}
