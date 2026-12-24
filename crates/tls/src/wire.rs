//! The way to a server that `duffos-fetch` takes, encrypted where the address
//! says so.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_fetch::{Wire, WireError};

use crate::error::{CertificateError, Seconds, TlsError};
use crate::{Library, Session, Trust};

/// What an encrypted connection needs of the computer beside its network.
pub trait Computer {
    /// The code that encrypts. It is asked for when the first encrypted connection is made, and not before.
    fn library(&mut self) -> Result<Library, TlsError>;

    /// The universal time, if the clock can be read.
    fn utc(&mut self) -> Option<Seconds>;

    /// The certificates of those who are trusted on this computer beside those
    /// that everybody trusts: the name of each file, and what is in it (DER).
    /// One that is no certificate is passed over.
    fn certificates(&mut self) -> Vec<(String, Vec<u8>)>;
}

/// A [`Wire`] on top of one that does not encrypt.
pub struct SecureWire<W: Wire, C: Computer> {
    plain: W,
    computer: C,
    /// Who is trusted, once somebody had to be. It stays the same as long as
    /// this wire is there.
    trust: Option<Arc<Trust>>,
    /// The first file that is among the certificates and cannot be used.
    passed_over: Option<String>,
    session: Option<Session>,
}

impl<W: Wire, C: Computer> SecureWire<W, C> {
    pub fn new(plain: W, computer: C) -> Self {
        Self { plain, computer, trust: None, passed_over: None, session: None }
    }

    /// Those whom everybody trusts, and those of this computer.
    fn trust(&mut self) -> Result<Arc<Trust>, TlsError> {
        if let Some(trust) = &self.trust {
            return Ok(trust.clone());
        }
        let mut trust = Trust::mozilla(self.computer.library()?);
        for (file, certificate) in self.computer.certificates() {
            if trust.add(&certificate).is_err() {
                self.passed_over.get_or_insert(file);
            }
        }
        Ok(self.trust.insert(Arc::new(trust)).clone())
    }

    fn agree(&mut self, host: &str, end_ms: u64) -> Result<Session, TlsError> {
        let utc = self.computer.utc().ok_or(TlsError::NoClock)?;
        let trust = self.trust()?;
        let left_ms = end_ms.saturating_sub(self.plain.now_ms());
        Session::connect(&mut self.plain, host, &trust, utc, left_ms).map_err(|error| match (error, &self.passed_over) {
            // Whoever has put that file there wants to know.
            (TlsError::Certificate(CertificateError::NotTrusted), Some(file)) => TlsError::PassedOver(file.clone()),
            (error, _) => error,
        })
    }
}

impl<W: Wire, C: Computer> Wire for SecureWire<W, C> {
    fn open(&mut self, secure: bool, host: &str, port: u16, ms: u64) -> Result<(), WireError> {
        self.close();
        let end_ms = self.plain.now_ms().saturating_add(ms);
        self.plain.open(false, host, port, ms)?;
        if secure {
            match self.agree(host, end_ms) {
                Ok(session) => self.session = Some(session),
                Err(error) => {
                    self.plain.close();
                    return Err(match error {
                        // The time was over.
                        TlsError::Wire(WireError::Quiet) => WireError::Failed(duffos_lang::Said::of(&error)),
                        error => error.into(),
                    });
                }
            }
        }
        Ok(())
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        match &mut self.session {
            // No bytes are none for whoever listens at the other end. A wire that has kept
            // some of what it was to send goes on with that.
            Some(session) if !bytes.is_empty() => session.send(&mut self.plain, bytes).map_err(Into::into),
            _ => self.plain.send(bytes),
        }
    }

    fn flush(&mut self, ms: u64) -> Result<(), WireError> {
        self.plain.flush(ms)
    }

    fn receive(&mut self, buffer: &mut [u8], ms: u64) -> Result<usize, WireError> {
        match &mut self.session {
            Some(session) => session.receive(&mut self.plain, buffer, ms).map_err(Into::into),
            None => self.plain.receive(buffer, ms),
        }
    }

    fn close(&mut self) {
        if let Some(mut session) = self.session.take() {
            // Whoever listens on the way cannot tell this from the end of what
            // was said. If it does not arrive, the server has lost nothing.
            let _ = session.end(&mut self.plain);
        }
        self.plain.close();
    }

    fn now_ms(&mut self) -> u64 {
        self.plain.now_ms()
    }
}

impl<W: Wire, C: Computer> Drop for SecureWire<W, C> {
    fn drop(&mut self) {
        self.close();
    }
}
