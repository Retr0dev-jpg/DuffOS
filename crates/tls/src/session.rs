//! One encrypted connection, on top of one that does not encrypt: what is carried from the one
//! to the other, and how long somebody waits for it.

use alloc::vec::Vec;
use core::fmt;

use duffos_fetch::{Wire, WireError};

use crate::error::{Seconds, TlsError};
use crate::library::{Channel, Stands, Trust};

/// Bytes are taken from the network in pieces of this size.
const PIECE_BYTES: usize = 8 * 1024;
/// What is to be sent is encrypted in pieces of this size: as much as one record
/// holds.
const RECORD_BYTES: usize = 16 * 1024;

/// An encrypted connection to a server that has shown who it is. The
/// connection under it belongs to whoever has made it, and every call is
/// handed it.
///
/// It can be handed to another thread, but only one at a time can use it:
///
/// ```
/// fn can_be_handed_over<T: Send>() {}
/// can_be_handed_over::<duffos_tls::Session>();
/// ```
///
/// ```compile_fail,E0277
/// fn can_be_shared<T: Sync>() {}
/// can_be_shared::<duffos_tls::Session>();
/// ```
pub struct Session {
    channel: Channel,
    /// What has just come from the server.
    incoming: Vec<u8>,
    /// What is to be sent to it.
    outgoing: Vec<u8>,
    /// The wire has kept some of what it was to send, and nobody was told so yet.
    is_behind: bool,
    /// One of the two has broken the rules, or something could not be sent,
    /// and there is no going on.
    failed: Option<TlsError>,
}

impl Session {
    /// Agrees with the server at the other end of `wire` on a key, within this
    /// many milliseconds, and makes sure that it is `host`: a name, or an
    /// address. `utc` is the time this computer says it is, for the dates of
    /// the certificates.
    pub fn connect(wire: &mut dyn Wire, host: &str, trust: &Trust, utc: Seconds, ms: u64) -> Result<Self, TlsError> {
        let mut session = Self {
            channel: trust.open(host, utc),
            incoming: Vec::new(),
            outgoing: Vec::new(),
            is_behind: false,
            failed: None,
        };
        let end_ms = wire.now_ms().saturating_add(ms);
        loop {
            session.pass_on(wire)?;
            if session.channel.state() != Stands::Agreeing {
                return Ok(session);
            }
            let left_ms = end_ms.saturating_sub(wire.now_ms());
            if left_ms == 0 {
                return Err(WireError::Quiet.into());
            }
            session.take_in(wire, left_ms)?;
        }
    }

    /// Sends all of the bytes. [`WireError::Quiet`] means what it does for the
    /// wire ([`Wire::send`]): that one has all of them and keeps what the server
    /// has not taken yet; the connection stands.
    pub fn send(&mut self, wire: &mut dyn Wire, bytes: &[u8]) -> Result<(), TlsError> {
        self.is_behind = false;
        for piece in bytes.chunks(RECORD_BYTES) {
            self.stands()?;
            self.channel.write(piece);
            self.pass_on(wire)?;
        }
        if self.is_behind { Err(WireError::Quiet.into()) } else { Ok(()) }
    }

    /// Receives bytes into `buffer` and says how many. Zero: the server has
    /// said that it was all. Nothing within this many milliseconds is
    /// [`WireError::Quiet`]; the connection stands.
    pub fn receive(&mut self, wire: &mut dyn Wire, buffer: &mut [u8], ms: u64) -> Result<usize, TlsError> {
        let end_ms = wire.now_ms().saturating_add(ms);
        let mut has_waited = false;
        loop {
            // What was in front of a mistake is right, and may be all that
            // somebody waits for. The mistake is told next time.
            let count = self.channel.read(buffer);
            if count != 0 {
                return Ok(count);
            }
            self.stands()?;
            if self.channel.state() == Stands::Ended {
                return Ok(0);
            }
            let left_ms = end_ms.saturating_sub(wire.now_ms());
            // A server can go on for ever with what is no byte for whoever
            // waits here, and he wants to be asked whether to go on.
            if has_waited && left_ms == 0 {
                return Err(WireError::Quiet.into());
            }
            self.take_in(wire, left_ms)?;
            has_waited = true;
            // What goes wrong here is told when nothing is there any more that came before it.
            let _ = self.pass_on(wire);
        }
    }

    /// Tells the server that nothing more comes.
    pub fn end(&mut self, wire: &mut dyn Wire) -> Result<(), TlsError> {
        self.stands()?;
        self.channel.end();
        self.pass_on(wire)
    }

    /// Whether there is any going on.
    fn stands(&self) -> Result<(), TlsError> {
        self.failed.clone().map_or(Ok(()), Err)
    }

    /// Waits for bytes and hands them over.
    fn take_in(&mut self, wire: &mut dyn Wire, ms: u64) -> Result<(), TlsError> {
        self.incoming.resize(PIECE_BYTES, 0);
        let came = wire.receive(&mut self.incoming, ms)?.min(PIECE_BYTES);
        // The connection under this one may end in good order. This one has
        // not, unless the server has said so.
        if came == 0 {
            return Err(TlsError::CutOff);
        }
        self.channel.give(&self.incoming[..came]);
        Ok(())
    }

    /// Sends what there is to send. After an error there is no going on, whatever
    /// it was: half of a record may have been sent.
    fn pass_on(&mut self, wire: &mut dyn Wire) -> Result<(), TlsError> {
        self.stands()?;
        self.outgoing.clear();
        loop {
            let there = self.outgoing.len();
            self.outgoing.resize(there + RECORD_BYTES, 0);
            let count = self.channel.take(&mut self.outgoing[there..]);
            self.outgoing.truncate(there + count);
            if count == 0 {
                break;
            }
        }
        // Without a byte, a wire that has kept some would wait until they are taken.
        let sent = if self.outgoing.is_empty() { Ok(()) } else { wire.send(&self.outgoing) };
        self.failed = match sent {
            // This was to tell the server why. Nothing depends on whether it arrives.
            _ if self.channel.state() == Stands::Failed => Some(self.channel.trouble()),
            Ok(()) => None,
            // That is no mistake: everything goes out in its order.
            Err(WireError::Quiet) => {
                self.is_behind = true;
                None
            }
            Err(error) => Some(error.into()),
        };
        self.stands()
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("stands", &self.channel.state()).finish_non_exhaustive()
    }
}
