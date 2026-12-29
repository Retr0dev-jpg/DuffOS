//! The way to a machine that takes its time.

use alloc::vec::Vec;

use crate::{Network, PlainWire, Wire, WireError};

/// How often it is asked whether to go on.
const ASKED_MS: u64 = 200;
/// After so long without a byte that the other side has taken, whoever sends hears of it.
const STALL_MS: u64 = 5000;

/// A [`Wire`] to a machine that takes a document as it works on it, and nothing while it
/// cannot go on: a printer that waits for paper. How long that takes nobody knows, so
/// nothing is an error here but the end of the connection. It sends everything as it is.
///
/// [`Wire::send`] answers [`WireError::Quiet`] when for five seconds nothing of what is to be
/// sent was taken.
///
/// While it waits it asks `goes_on` again and again whether to go on. If not, that is
/// [`WireError::Stopped`]. While a name is looked for and a connection made that is for the
/// [`Network`] to ask.
pub struct PatientWire<N: Network, G: FnMut() -> bool> {
    plain: PlainWire<N>,
    goes_on: G,
    /// What is to be sent and was not taken yet.
    rest: Vec<u8>,
}

impl<N: Network, G: FnMut() -> bool> PatientWire<N, G> {
    pub fn new(network: N, goes_on: G) -> Self {
        Self { plain: PlainWire::new(network), goes_on, rest: Vec::new() }
    }

    /// Whoever has asked to stop hears that before anything else.
    fn ask(&mut self) -> Result<(), WireError> {
        if (self.goes_on)() { Ok(()) } else { Err(WireError::Stopped) }
    }

    /// Waits for something so long, and asks meanwhile whether to go on.
    fn in_steps<T>(
        &mut self,
        ms: u64,
        mut wait: impl FnMut(&mut PlainWire<N>, u64) -> Result<T, WireError>,
    ) -> Result<T, WireError> {
        let end_ms = self.plain.now_ms().saturating_add(ms);
        loop {
            self.ask()?;
            let left_ms = end_ms.saturating_sub(self.plain.now_ms());
            match wait(&mut self.plain, left_ms.min(ASKED_MS)) {
                Err(WireError::Quiet) if left_ms > ASKED_MS => {}
                come => return come,
            }
        }
    }
}

impl<N: Network, G: FnMut() -> bool> Wire for PatientWire<N, G> {
    fn open(&mut self, secure: bool, host: &str, port: u16, ms: u64) -> Result<(), WireError> {
        self.rest.clear();
        self.ask()?;
        self.plain.open(secure, host, port, ms)
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        self.rest.extend_from_slice(bytes);
        let (mut sent, mut since_ms) = (0, self.plain.now_ms());
        while sent < self.rest.len() {
            self.ask()?;
            match self.plain.send_some(&self.rest[sent..], ASKED_MS) {
                Ok(count) => {
                    sent += count;
                    since_ms = self.plain.now_ms();
                }
                Err(WireError::Quiet) if self.plain.now_ms().saturating_sub(since_ms) >= STALL_MS => {
                    self.rest.drain(..sent);
                    return Err(WireError::Quiet);
                }
                Err(WireError::Quiet) => {}
                Err(error) => return Err(error),
            }
        }
        self.rest.clear();
        Ok(())
    }

    fn flush(&mut self, ms: u64) -> Result<(), WireError> {
        self.send(&[])?;
        self.in_steps(ms, |plain, ms| plain.flush(ms))
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        self.in_steps(ms, |plain, ms| plain.receive(buffer, ms))
    }

    fn close(&mut self) {
        self.rest.clear();
        self.plain.close();
    }

    fn give_up(&mut self) {
        self.rest.clear();
        self.plain.give_up();
    }

    fn leave(&mut self) {
        self.rest.clear();
        self.plain.leave();
    }

    fn ends(&self) -> bool {
        self.plain.ends()
    }

    fn now_ms(&mut self) -> u64 {
        self.plain.now_ms()
    }
}
