//! What is said to a device until it reports, in the order that works with most of them.
//!
//! The standard is short about it, and makers have read it differently. A device can be
//! asleep and wake by being asked, so that the first question goes without an answer; it
//! can forget to say that it has begun anew; it can want to be told once more that it is
//! on. Nothing of that is taken for a fault as long as the device answers in the end.

use core::fmt;

use super::{Answer, DESCRIPTOR_BYTES, Descriptor, DescriptorFault, Kind, LENGTH_BYTES, Request, answer};
use crate::designware::Fault;

/// The way to a device.
pub trait Bus {
    /// Writes to the device, and then reads as many bytes as there is room for in `read`, in
    /// one transfer.
    fn exchange(&mut self, write: &[u8], read: &mut [u8]) -> Result<(), Fault>;
    /// Lets time pass. Returns `false` if there is none left, because the computer is being
    /// switched off.
    fn rest(&mut self, ms: u64) -> bool;
}

/// Why a device cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Bus(Fault),
    /// What it says about itself makes no sense.
    Descriptor(DescriptorFault),
    /// Its report descriptor, or a report, is longer than any can be.
    TooLong(usize),
    /// It has answered with something else than what it was asked for.
    NoReport,
    /// Its report has a length that cannot be.
    Rubbish(u16),
    /// The computer is being switched off.
    Stopped,
}

impl From<Fault> for Trouble {
    fn from(fault: Fault) -> Self {
        Trouble::Bus(fault)
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::Bus(fault) => fault.fmt(f),
            Trouble::Descriptor(fault) => write!(f, "what it says about itself makes no sense: {fault}"),
            Trouble::TooLong(bytes) => write!(f, "it wants to say {bytes} bytes at once, which is too much"),
            Trouble::NoReport => f.write_str("it did not answer with the report that it was asked for"),
            Trouble::Rubbish(length) => write!(f, "it answers with reports that cannot be right (of {length} bytes)"),
            Trouble::Stopped => f.write_str("the computer is being switched off"),
        }
    }
}

/// So often something is asked before the device is given up.
const TRIES: usize = 3;
/// And so long is waited in between, which is enough for one to wake up.
const TRY_AGAIN_MS: u64 = 100;
/// So long a device is left alone after it was told that it is on.
const AWAKE_MS: u64 = 100;
/// So long it may take to begin anew, and so often is looked. It is asked again and again,
/// because there may be no line by which it says that it is done.
const RESET_MS: u64 = 5_000;
const RESET_LOOK_MS: u64 = 20;
/// Without that line the empty report by which it says so looks like the one for no news, with which
/// some answer while they are still at it. So it is not believed before this time.
const RESET_LEAST_MS: u64 = 100;
/// One that has said nothing at all until then, as some do, is not waited for any longer.
const RESET_SILENT_MS: u64 = 1_000;

/// Tries something a few times. The last trouble is the one that counts.
fn insist<B: Bus, T>(bus: &mut B, mut ask: impl FnMut(&mut B) -> Result<T, Trouble>) -> Result<T, Trouble> {
    for _ in 1..TRIES {
        match ask(bus) {
            // That will not get better.
            Err(trouble @ Trouble::Bus(Fault::Gone | Fault::Stuck)) => return Err(trouble),
            Err(_) if !bus.rest(TRY_AGAIN_MS) => return Err(Trouble::Stopped),
            Err(_) => {}
            Ok(answer) => return Ok(answer),
        }
    }
    ask(bus)
}

impl Descriptor {
    /// Reads the descriptor from the register that the tables of the firmware name. It is the
    /// first thing that a device is asked, so this is where it shows whether anybody is
    /// there.
    pub fn read(bus: &mut impl Bus, register: u16) -> Result<Self, Trouble> {
        insist(bus, |bus| {
            let mut bytes = [0; DESCRIPTOR_BYTES];
            bus.exchange(Request::register(register).as_slice(), &mut bytes)?;
            Self::parse(&bytes).map_err(Trouble::Descriptor)
        })
    }

    /// Switches the device on and has it begin anew. `room` has room for its longest
    /// report.
    pub fn start(&self, bus: &mut impl Bus, room: &mut [u8]) -> Result<(), Trouble> {
        insist(bus, |bus| Ok(bus.exchange(self.set_power(true).as_slice(), &mut [])?))?;
        if !bus.rest(AWAKE_MS) {
            return Err(Trouble::Stopped);
        }
        insist(bus, |bus| Ok(bus.exchange(self.reset().as_slice(), &mut [])?))?;
        self.wait_for_reset(bus, room)?;
        // Some have forgotten it. The others are on already and need not even listen.
        let _ = bus.exchange(self.set_power(true).as_slice(), &mut []);
        Ok(())
    }

    /// Waits until a device has begun anew, or until it is clear that it will not say so. Then
    /// it may well work.
    fn wait_for_reset(&self, bus: &mut impl Bus, room: &mut [u8]) -> Result<(), Trouble> {
        // An empty report is what it says when it is done, and it says it once. That is not the same
        // as to say nothing at all.
        let mut has_said = false;
        for look in 1..=RESET_MS / RESET_LOOK_MS {
            if !bus.rest(RESET_LOOK_MS) {
                return Err(Trouble::Stopped);
            }
            let waited_ms = look * RESET_LOOK_MS;
            match bus.exchange(&[], room) {
                Ok(()) => {
                    has_said |= room.starts_with(&[0; LENGTH_BYTES]);
                    if has_said && waited_ms >= RESET_LEAST_MS || waited_ms >= RESET_SILENT_MS {
                        break;
                    }
                }
                // It may be unable to listen just now.
                Err(Fault::NobodyAnswers(_)) => {}
                Err(fault) => return Err(fault.into()),
            }
        }
        Ok(())
    }

    /// Reads the report descriptor into `room`, which has room for the longest there can be.
    /// Returns its bytes.
    pub fn read_report_descriptor<'r>(&self, bus: &mut impl Bus, room: &'r mut [u8]) -> Result<&'r [u8], Trouble> {
        let length = usize::from(self.report_descriptor_bytes);
        let bytes = room.get_mut(..length).ok_or(Trouble::TooLong(length))?;
        insist(bus, |bus| Ok(bus.exchange(Request::register(self.report_descriptor).as_slice(), bytes)?))?;
        Ok(bytes)
    }

    /// Asks for a feature report of `bytes` bytes. `room` has room for it and its length.
    /// Returns what the device has answered.
    pub fn get_feature<'r>(&self, bus: &mut impl Bus, number: u8, bytes: usize, room: &'r mut [u8]) -> Result<&'r [u8], Trouble> {
        let room = room.get_mut(..LENGTH_BYTES + bytes).ok_or(Trouble::TooLong(bytes))?;
        bus.exchange(self.get_report(Kind::Feature, number).as_slice(), room)?;
        match answer(room) {
            Answer::Report(report) => Ok(report),
            Answer::Nothing | Answer::Rubbish(_) => Err(Trouble::NoReport),
        }
    }

    /// Sends a report. If the reports have numbers, its number is the first byte. `room` has
    /// room for it and for what stands before it.
    pub fn send(&self, bus: &mut impl Bus, kind: Kind, number: u8, report: &[u8], room: &mut [u8]) -> Result<(), Trouble> {
        let too_long = Trouble::TooLong(report.len());
        let request = self.set_report(kind, number, report.len()).ok_or(too_long)?;
        let before = request.as_slice();
        let whole = room.get_mut(..before.len() + report.len()).ok_or(too_long)?;
        whole[..before.len()].copy_from_slice(before);
        whole[before.len()..].copy_from_slice(report);
        Ok(bus.exchange(whole, &mut [])?)
    }
}
