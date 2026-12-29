//! Transfers for programs that drive a device themselves.
//!
//! A driver of the kernel knows its device: it says how long an answer may take, and
//! what is not there by then is a failure. A program waits for things that may never
//! come, or that take as long as it takes somebody to put paper into a printer. So it says
//! itself how long it waits, and it can be ended at any moment, or its user
//! can want it to stop ([`Limit`]). What was moved by then has been moved: a printer that
//! gets the same bytes again prints them twice. So a transfer that is called off says how
//! far it came ([`send`], [`receive`]).

use super::*;

/// The least time a device gets for a transfer: one look at the clock is not enough to find
/// out whether it has something to say.
const LEAST_MS: u64 = 2 * time::MS_PER_TICK;
/// Bytes that [`send`] and [`receive`] move at most: as many as one TRB describes. A buffer
/// of that size at a multiple of it has no boundary in the middle of a packet, whatever the
/// size of the packets is.
pub const MAX_BYTES: usize = 64 * 1024;

/// How long whoever has asked for a transfer waits for it.
pub struct Limit<'a> {
    milliseconds: u64,
    deadline: Deadline,
    /// Whether nobody wants it any more. Asked a hundred times a second.
    stop: Option<&'a dyn Fn() -> bool>,
}

impl<'a> Limit<'a> {
    /// So many milliseconds from now, whatever happens.
    pub fn of_ms(milliseconds: u64) -> Self {
        Self {
            milliseconds,
            deadline: Deadline::after_ms(milliseconds),
            stop: None,
        }
    }

    /// The same from now on, for whoever has waited for his turn: a device that was busy with
    /// what somebody else has asked it has not taken too long for something it was not asked
    /// yet. A program says how long it waits for all of it.
    pub(super) fn in_turn(&self) -> Self {
        match self.stop {
            None => Self::of_ms(self.milliseconds),
            Some(_) => Self { ..*self },
        }
    }

    /// So many milliseconds from now ([`duffos_abi::FOREVER`]: without a limit), or until
    /// `stop` says that the program does not wait any more.
    pub fn for_program(milliseconds: u64, stop: &'a dyn Fn() -> bool) -> Self {
        Self {
            milliseconds,
            deadline: Deadline::after_ms(milliseconds.max(LEAST_MS)),
            stop: Some(stop),
        }
    }

    pub(super) fn is_for_a_program(&self) -> bool {
        self.stop.is_some()
    }

    /// Why nobody waits any longer, if that is so.
    pub fn is_over(&self) -> Option<UsbError> {
        if self.stop.is_some_and(|stop| stop()) {
            Some(UsbError::CalledOff)
        } else {
            self.deadline.expired().then_some(UsbError::Timeout)
        }
    }
}

/// Sends bytes, [`MAX_BYTES`] at most, over a bulk or interrupt endpoint to the device.
/// Returns how many the device has taken: fewer than there are if it did not take the rest
/// in time. [`UsbError::Timeout`] or [`UsbError::CalledOff`] if it has taken none.
pub fn send(id: DeviceId, index: u8, data: &[u8], limit: &Limit) -> Result<usize, UsbError> {
    make_room_at(id, index, data.len())?;
    move_bytes(id, index, data.len(), limit, |room| room.write(0, data), |_, _| ())
}

/// Fills `data`, [`MAX_BYTES`] at most and as many as a whole number of packets have, over a
/// bulk or interrupt endpoint of the device. Returns how many have come: it is over when a
/// packet was not full, or the time was.
pub fn receive(id: DeviceId, index: u8, data: &mut [u8], limit: &Limit) -> Result<usize, UsbError> {
    make_room_at(id, index, data.len())?;
    move_bytes(id, index, data.len(), limit, |_| (), |room, moved| room.read(0, &mut data[..moved]))
}

/// Gives an endpoint a buffer that holds `length` bytes, if the one it has does not.
fn make_room_at(id: DeviceId, index: u8, length: usize) -> Result<(), UsbError> {
    if length > MAX_BYTES {
        return Err(UsbError::Misuse);
    }
    let has_room = |endpoint: &Endpoint| endpoint.room.as_ref().is_some_and(|room| room.len() >= length);
    if with_host(id.host, |host| Ok(has_room(host.slot(id)?.endpoint(index)?)))? {
        return Ok(());
    }
    let size = length.max(PAGE_BYTES).next_power_of_two();
    let mut room = Some(DmaBuffer::aligned(size, size).ok_or(UsbError::OutOfMemory)?);
    // The old one is dropped after the lock.
    with_host(id.host, |host| {
        let endpoint = host.slot(id)?.endpoint(index)?;
        if endpoint.broken {
            // The controller may still write to the one there is.
            return Err(UsbError::Endpoint);
        }
        if endpoint.is_busy() {
            return Err(UsbError::Misuse);
        }
        core::mem::swap(&mut endpoint.room, &mut room);
        Ok(())
    })
}

/// Moves `length` bytes between the device and the buffer of an endpoint, which `before`
/// fills and `after` empties.
fn move_bytes(
    id: DeviceId,
    index: u8,
    length: usize,
    limit: &Limit,
    before: impl FnOnce(&mut DmaBuffer),
    after: impl FnOnce(&mut DmaBuffer, usize),
) -> Result<usize, UsbError> {
    let over = with_host(id.host, |host| {
        let endpoint = host.slot(id)?.endpoint(index)?;
        // Nor may the buffer be filled while something else is under way with it.
        if endpoint.is_busy() || endpoint.broken {
            return Err(if endpoint.broken { UsbError::Endpoint } else { UsbError::Misuse });
        }
        let room = endpoint.room.as_mut().filter(|room| room.len() >= length).ok_or(UsbError::Misuse)?;
        before(room);
        let buffer = room.phys();
        host.start_transfer(id, index, buffer, length)
    })?;
    let moved = match wait_for_transfer(id, index, &over, limit) {
        Ok(moved) => moved,
        Err(error @ (UsbError::Timeout | UsbError::CalledOff)) => call_off(id, index)?.ok_or(error)?,
        Err(error) => return Err(after_failure(id, index, error)),
    };
    let moved = moved.min(length);
    with_host(id.host, |host| {
        if let Some(room) = host.slot(id)?.endpoint(index)?.room.as_mut() {
            after(room, moved);
        }
        Ok(moved)
    })
}

/// Has the controller stop in the middle of a transfer, and returns how many bytes it has
/// moved; `None` if the device has said nothing at all. The endpoint is ready for the next one
/// then.
fn call_off(id: DeviceId, index: u8) -> Result<Option<usize>, UsbError> {
    // It says where it has stopped before it says that it has done what it was told, and
    // if the transfer came to its end a moment before, how that went is there by then too.
    // If it does not stop, that is a matter for `after_failure`.
    let _ = stop_endpoint(id, index);
    let (outcome, stopped_after) = with_host(id.host, |host| {
        let endpoint = host.slot(id)?.endpoint(index)?;
        Ok((endpoint.outcome.take(), endpoint.stopped_after.take()))
    })?;
    let moved = match outcome {
        // It has come to its end, and that can be a packet with nothing in it.
        Some(Ok(moved)) => return Ok(Some(moved)),
        Some(Err(error)) => return Err(after_failure(id, index, error)),
        None => stopped_after.unwrap_or(0),
    };
    match after_failure(id, index, UsbError::CalledOff) {
        UsbError::CalledOff => Ok((moved > 0).then_some(moved)),
        fatal => Err(fatal),
    }
}
