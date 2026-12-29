//! A printer behind a USB cable: what it can be asked, and which ways lead to it.
//!
//! The "USB Device Class Definition for Printing Devices" 1.1 knows three requests: who the
//! printer is ([`device_id`], [`Identity`](crate::id::Identity)), how it is ([`port_status`],
//! [`trouble`]), and that it is to forget what it has got ([`soft_reset`]). Beside that there are
//! two kinds of ways:
//!
//! * a pipe into which a document goes in a language that the printer reads, and another one,
//!   which not every printer has, out of which comes what it has to say about that;
//! * IPP as on the network ("USB Print Device Class: IPP Protocol Specification" 1.0). HTTP goes
//!   over the same two pipes, one request after the other. Such a printer mostly has
//!   that more than once, for as many things at a time.
//!
//! [`Roads`] finds them in what the printer says about its interfaces. Whoever drives the
//! interfaces is a [`Cable`] here, and does no more than move bytes.

use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;

use duffos_fetch::{Network, WireError};
use duffos_kcore::usb::configuration::{self, Setting};
use duffos_kcore::usb::{ClassCode, Setup, TransferType, class};
use duffos_lang::said;
use duffos_net::{IpAddress, Ipv4};

use crate::trouble::Trouble;

/// The one kind of printers there is.
const SUBCLASS: u8 = 1;
/// A pipe to the printer only, one in each direction, and those for IPP. (3 is for printers
/// that are several devices at once, IEEE 1284.4, and is not spoken here.)
const ONE_WAY: u8 = 1;
const BOTH_WAYS: u8 = 2;
const IPP: u8 = 4;

/// The longest answer to [`device_id`] that is read.
pub const MOST_ID_BYTES: u16 = 1024;
const GET_DEVICE_ID: u8 = 0;
const GET_PORT_STATUS: u8 = 1;
const SOFT_RESET: u8 = 2;
/// Whom a request of a class is for: "something else".
const TO_OTHER: u8 = 0x23;

/// Asks a printer who it is.
pub fn device_id(interface: u8, setting: u8) -> Setup {
    // This one request has the number of the interface in the other half.
    let index = u16::from_be_bytes([interface, setting]);
    Setup { index, ..Setup::class_interface(true, GET_DEVICE_ID, 0, interface, MOST_ID_BYTES) }
}

/// Asks it how it is. The answer is a byte ([`trouble`]).
pub fn port_status(interface: u8) -> Setup {
    Setup::class_interface(true, GET_PORT_STATUS, 0, interface, 1)
}

/// Has it forget what it has got and not printed yet. The first is how it is asked today; a
/// printer that refuses that is of the time when the standard said the second.
pub fn soft_reset(interface: u8) -> [Setup; 2] {
    let today = Setup::class_interface(false, SOFT_RESET, 0, interface, 0);
    [today, Setup { request_type: TO_OTHER, ..today }]
}

/// What keeps a printer from printing, by its answer to [`port_status`]. The bits are the
/// wires that the cables for printers once had.
pub fn trouble(status: u8) -> Option<Trouble> {
    const NO_ERROR: u8 = 0x08;
    const SELECTED: u8 = 0x10;
    const PAPER_EMPTY: u8 = 0x20;
    match status {
        // The others are always zero. What sends them does not know what it says.
        _ if status & !(NO_ERROR | SELECTED | PAPER_EMPTY) != 0 => None,
        _ if status & PAPER_EMPTY != 0 => Some(Trouble::NoPaper),
        _ if status & NO_ERROR == 0 => Some(Trouble::Other),
        _ if status & SELECTED == 0 => Some(Trouble::Paused),
        _ => None,
    }
}

/// Whether an interface is one of a printer.
pub fn is_printer(code: &ClassCode) -> bool {
    code.class == class::PRINTER && code.subclass == SUBCLASS
}

/// An interface in one of its settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Road {
    pub interface: u8,
    pub setting: u8,
}

/// The ways that lead to a printer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roads {
    /// The way for documents in a language of the printer.
    pub raw: Option<Road>,
    /// Those for IPP, each in another interface.
    pub ipp: Vec<Road>,
}

impl Roads {
    /// Finds them in a configuration, as the device has sent it.
    pub fn of(configuration: &[u8]) -> Self {
        let settings = || configuration::settings(configuration).filter(|setting| is_printer(&setting.header.code));
        let has_pipe = |setting: &Setting<'_>, to_host| setting.find_endpoint(TransferType::Bulk, to_host).is_some();
        let road = |setting: Setting<'_>| Road { interface: setting.header.number, setting: setting.header.setting };
        let of_kind = |protocol| settings().find(|setting| setting.header.code.protocol == protocol && has_pipe(setting, false));
        let mut roads = Self { raw: of_kind(BOTH_WAYS).or_else(|| of_kind(ONE_WAY)).map(road), ipp: Vec::new() };
        for setting in settings().filter(|setting| setting.header.code.protocol == IPP) {
            let road = road(setting);
            if has_pipe(&setting, false) && has_pipe(&setting, true) && roads.ipp.iter().all(|other| other.interface != road.interface) {
                roads.ipp.push(road);
            }
        }
        roads
    }
}

/// An interface of a printer that a program has for itself, in the setting in which it is
/// used. (`sdk::usb::Interface` is what there is of that on the running system.)
///
/// [`WireError::Quiet`] is a time that is over without a byte, [`WireError::Stopped`] a program that
/// is to end.
pub trait Cable {
    /// Sends bytes, and says how many the printer has taken in this time.
    fn write(&self, bytes: &[u8], ms: u64) -> Result<usize, WireError>;
    /// Receives what the printer has to say. The room is for whole packets. Some printers answer at
    /// once without a byte while they have nothing to say. Whoever moves the bytes lets a moment pass
    /// then: here it is asked again.
    fn read(&self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError>;
    /// The answer to [`port_status`], if there is one.
    fn status(&self) -> Option<u8>;
    /// Has the printer forget what it has got ([`soft_reset`]), and begins anew.
    fn reset(&self);
    /// Whether the printer is still plugged in, as far as the calls before have shown.
    fn is_there(&self) -> bool;
    /// Milliseconds since some moment in the past.
    fn now_ms(&self) -> u64;
}

/// So long a line is listened to on which an answer is late, before the next question. When
/// something has come, it is over after a pause of [`PAUSE_MS`].
const LATE_MS: u64 = 2000;
const PAUSE_MS: u64 = 200;
/// After so many times without an answer the printer is told to begin anew.
const MOST_LATE: u32 = 4;

/// A cable over which IPP goes. There is one conversation at a time.
pub struct Line<'a> {
    cable: &'a dyn Cable,
    is_in_use: Cell<bool>,
    /// An answer is still to come, for which nobody waits any more; and it did not come so many
    /// times. (Nothing if none is.)
    late: Cell<u32>,
}

impl<'a> Line<'a> {
    pub fn new(cable: &'a dyn Cable) -> Self {
        Self { cable, is_in_use: Cell::new(false), late: Cell::new(0) }
    }

    pub(crate) fn is_there(&self) -> bool {
        self.cable.is_there()
    }

    /// Passes over an answer that comes late. Whether it has come, or there is none.
    fn pass_over(&self) -> Result<bool, WireError> {
        if self.late.get() == 0 {
            return Ok(true);
        }
        let (mut buffer, mut has_come) = (vec![0; 4096], false);
        let begun_ms = self.cable.now_ms();
        let (mut until_ms, end_ms) = (begun_ms.saturating_add(LATE_MS), begun_ms.saturating_add(2 * LATE_MS));
        loop {
            let now_ms = self.cable.now_ms();
            if now_ms >= until_ms {
                break;
            }
            match self.cable.read(&mut buffer, until_ms - now_ms) {
                Ok(0) => {}
                Ok(_) => (has_come, until_ms) = (true, self.cable.now_ms().saturating_add(PAUSE_MS).min(end_ms)),
                Err(WireError::Quiet) => break,
                Err(error) => return Err(error),
            }
        }
        self.late.set(if has_come { 0 } else { self.late.get().saturating_add(1) });
        Ok(has_come)
    }

    /// Has the printer forget everything that was said over this line.
    fn begin_anew(&self) {
        self.cable.reset();
        self.late.set(0);
    }

    /// Whoever has the cable next knows nothing of an answer that is late.
    pub(crate) fn settle(&self) {
        if matches!(self.pass_over(), Ok(false)) {
            self.begin_anew();
        }
    }
}

/// The lines to a printer as a network, on which whoever connects gets one that nobody uses.
pub(crate) struct Lines<'a>(pub &'a [Line<'a>]);

impl<'a> Network for Lines<'a> {
    type Socket = &'a Line<'a>;

    fn offline(&mut self) -> Option<&'static str> {
        None
    }

    fn resolve(&mut self, _name: &str, _port: u16, _ms: u64) -> Result<Vec<IpAddress>, WireError> {
        // There is one printer, whatever it is called.
        Ok(vec![Ipv4::new(127, 0, 0, 1).into()])
    }

    fn connect(&mut self, _address: IpAddress, _port: u16, _ms: u64) -> Result<Self::Socket, WireError> {
        let in_use = || WireError::Failed(said!("the cable is in use for something else"));
        // Best is one on which nothing is late.
        let line = self.0.iter().filter(|line| !line.is_in_use.get()).min_by_key(|line| line.late.get()).ok_or_else(in_use)?;
        if !line.pass_over()? {
            // Some printers forget everything they have when they are told to forget what came over one
            // line. So that has to wait while a document is on its way over another.
            if line.late.get() <= MOST_LATE || self.0.iter().any(|line| line.is_in_use.get()) {
                return Err(in_use());
            }
            line.begin_anew();
        }
        line.is_in_use.set(true);
        Ok(line)
    }

    fn send(&mut self, line: &mut Self::Socket, bytes: &[u8], ms: u64) -> Result<usize, WireError> {
        line.cable.write(bytes, ms)
    }

    fn flush(&mut self, _line: &mut Self::Socket, _ms: u64) -> Result<(), WireError> {
        // What was taken is in the printer.
        Ok(())
    }

    fn receive(&mut self, line: &mut Self::Socket, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        let end_ms = line.cable.now_ms().saturating_add(ms);
        loop {
            // A packet without bytes means nothing here: nobody hangs up a cable.
            match line.cable.read(buffer, end_ms.saturating_sub(line.cable.now_ms())) {
                Ok(0) if line.cable.now_ms() < end_ms => {}
                Ok(0) => return Err(WireError::Quiet),
                come => return come,
            }
        }
    }

    fn close(&mut self, line: Self::Socket) {
        line.is_in_use.set(false);
    }

    fn give_up(&mut self, line: Self::Socket) {
        // The printer may wait for the rest of a document.
        line.begin_anew();
        line.is_in_use.set(false);
    }

    fn leave(&mut self, line: Self::Socket) {
        // It has the question, and is slow, or busy with a document. It is not to forget that one.
        line.late.set(1);
        line.is_in_use.set(false);
    }

    fn ends(&self) -> bool {
        false
    }

    fn now_ms(&mut self) -> u64 {
        self.0.first().map_or(0, |line| line.cable.now_ms())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An interface in a setting, with a pipe to the printer and one from it.
    fn setting(number: u8, setting: u8, code: [u8; 3], (to_it, from_it): (bool, bool)) -> Vec<u8> {
        let mut bytes = vec![9, 4, number, setting, u8::from(to_it) + u8::from(from_it), code[0], code[1], code[2], 0];
        bytes.extend([7, 5, number * 2 + 1, 2, 0, 2, 0].iter().filter(|_| to_it));
        bytes.extend([7, 5, 0x80 | (number * 2 + 2), 2, 0, 2, 0].iter().filter(|_| from_it));
        bytes
    }

    fn roads(settings: &[Vec<u8>]) -> Roads {
        let body = settings.concat();
        let mut bytes = vec![9, 2, 0, 0, 2, 1, 0, 0x80, 50];
        bytes.extend(body);
        let [low, high] = (bytes.len() as u16).to_le_bytes();
        (bytes[2], bytes[3]) = (low, high);
        Roads::of(&bytes)
    }

    fn road(interface: u8, setting: u8) -> Road {
        Road { interface, setting }
    }

    #[test]
    fn the_ways_to_a_printer_are_found() {
        const BOTH: (bool, bool) = (true, true);
        // One that is old, and one that has everything that some have: a scanner first, a pipe in one direction
        // and then in both.
        assert_eq!(roads(&[setting(0, 0, [7, 1, 1], (true, false))]), Roads { raw: Some(road(0, 0)), ipp: vec![] });
        let several = [
            setting(0, 0, [0xFF, 0xCC, 0], BOTH),
            setting(1, 0, [7, 1, 1], (true, false)),
            setting(1, 1, [7, 1, 2], BOTH),
            setting(1, 2, [7, 1, 3], BOTH),
        ];
        assert_eq!(roads(&several), Roads { raw: Some(road(1, 1)), ipp: vec![] });
        // One of today.
        let today = [
            setting(0, 0, [7, 1, 2], BOTH),
            setting(0, 1, [7, 1, 4], BOTH),
            setting(1, 0, [0xFF, 4, 1], BOTH),
            setting(1, 1, [7, 1, 4], BOTH),
            setting(1, 2, [7, 1, 4], BOTH),
        ];
        assert_eq!(roads(&today), Roads { raw: Some(road(0, 0)), ipp: vec![road(0, 1), road(1, 1)] });
        // A pipe that is missing, another kind of thing, nothing at all.
        let broken = [setting(0, 0, [7, 1, 2], (false, true)), setting(1, 0, [7, 1, 4], (true, false)), setting(2, 0, [7, 2, 2], BOTH)];
        assert_eq!(roads(&broken), Roads::default());
        assert_eq!(Roads::of(&[]), Roads::default());
    }

    #[test]
    fn the_requests_are_those_of_the_standard() {
        let bytes = |setup: Setup| setup.to_u64().to_le_bytes();
        assert_eq!(bytes(device_id(2, 1)), [0xA1, 0, 0, 0, 1, 2, 0, 4]);
        assert_eq!(bytes(port_status(2)), [0xA1, 1, 0, 0, 2, 0, 1, 0]);
        assert_eq!(soft_reset(2).map(bytes), [[0x21, 2, 0, 0, 2, 0, 0, 0], [0x23, 2, 0, 0, 2, 0, 0, 0]]);
    }

    #[test]
    fn a_printer_says_with_three_bits_how_it_is() {
        for (status, wrong) in [
            (0x18, None),
            (0x38, Some(Trouble::NoPaper)),
            (0x20, Some(Trouble::NoPaper)),
            (0x10, Some(Trouble::Other)),
            (0x00, Some(Trouble::Other)),
            (0x08, Some(Trouble::Paused)),
            // That is no state a printer can be in.
            (0xFF, None),
            (0x39, None),
        ] {
            assert_eq!(trouble(status), wrong, "{status:#x}");
        }
    }
}
