//! One encrypted connection: what goes into it and what comes out.
//!
//! `rustls` neither sends nor receives. It is handed what has come, and says
//! what is to be sent, or what was hidden in it.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use duffos_fetch::{Wire, WireError};
use rustls::client::{ClientConfig, Resumption, UnbufferedClientConnection};
use rustls::pki_types::{ServerName, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, InsufficientSizeError, UnbufferedStatus};
use rustls::version::{TLS12, TLS13};
use rustls::{AlertDescription, Error, InvalidMessage};

use crate::error::{CertificateError, Seconds, TlsError};
use crate::trust::{LIST_MADE, Trust, Verifier, moment};

/// Bytes are taken from the network in pieces of this size.
const PIECE_BYTES: usize = 8 * 1024;
/// What is to be sent is hidden in pieces of this size: as much as one record
/// holds.
const RECORD_BYTES: usize = 16 * 1024;
/// What a record has beside that, in every version and with every cipher.
const BESIDE_BYTES: usize = 64;
/// The most that is kept of what has come and cannot be read yet, because more
/// of it has to come: no record is longer than 16 KiB and a few bytes, but the
/// certificates of a server have to be there all at once.
const MOST_KEPT: usize = 128 * 1024;

/// An encrypted connection to a server that has shown who it is. The
/// connection under it belongs to whoever has made it, and every call is
/// handed it.
pub struct Session {
    tls: UnbufferedClientConnection,
    /// What has come and was not read yet.
    incoming: Vec<u8>,
    /// What is to be sent.
    outgoing: Vec<u8>,
    /// What was hidden in what has come, from `taken` on.
    plain: Vec<u8>,
    taken: usize,
    /// The wire has kept some of what it was to send, and nobody was told so yet.
    is_behind: bool,
    /// The server has said that nothing more comes.
    ended: bool,
    /// One of the two has broken the rules, or something could not be sent,
    /// and there is no going on.
    failed: Option<TlsError>,
}

/// What `rustls` is to do as soon as it can.
enum Job<'a> {
    Send(&'a [u8]),
    /// Tell the server that nothing more comes.
    End,
}

/// Where a connection stands when there is nothing left to do but wait.
#[derive(PartialEq, Eq)]
enum Stands {
    /// The two have not agreed yet, and the server is to say something.
    Agreeing,
    Open,
}

impl Session {
    /// Agrees with the server at the other end of `wire` on a key, within this
    /// many milliseconds, and makes sure that it is `host`: a name, or an
    /// address. `utc` is the time this computer says it is, for the dates of
    /// the certificates.
    pub fn connect(wire: &mut dyn Wire, host: &str, trust: &Arc<Trust>, utc: Seconds, ms: u64) -> Result<Self, TlsError> {
        if utc < LIST_MADE {
            return Err(TlsError::Clock(utc));
        }
        // One of IPv6 has brackets in an address on the web, and none in a
        // certificate.
        let name = ServerName::try_from(host.trim_matches(['[', ']']).to_string())
            .map_err(|_| CertificateError::WrongName { server: host.into(), names: Vec::new() })?;
        let verifier = Arc::new(Verifier::new(trust.clone(), host));
        // The only way to say who looks at the certificates is called
        // dangerous, because it could be somebody who does not look. This one
        // does (`trust.rs`), and there is no other in this crate.
        let mut config = ClientConfig::builder_with_details(trust.provider.clone(), Arc::new(Clock(utc)))
            .with_protocol_versions(&[&TLS13, &TLS12])
            .map_err(broken)?
            .dangerous()
            .with_custom_certificate_verifier(verifier.clone())
            .with_no_client_auth();
        // Every connection is a new one: a server could tell by an old one
        // who it is that comes back.
        config.resumption = Resumption::disabled();
        let mut session = Self {
            tls: UnbufferedClientConnection::new(Arc::new(config), name).map_err(broken)?,
            incoming: Vec::new(),
            outgoing: Vec::new(),
            plain: Vec::new(),
            taken: 0,
            is_behind: false,
            ended: false,
            failed: None,
        };
        let agreed = session.agree(wire, ms);
        match (agreed, verifier.wrong.get()) {
            (Err(_), Some(wrong)) => Err(wrong.clone().into()),
            (agreed, _) => agreed.map(|()| session),
        }
    }

    fn agree(&mut self, wire: &mut dyn Wire, ms: u64) -> Result<(), TlsError> {
        let end_ms = wire.now_ms().saturating_add(ms);
        while self.go_on(wire, None)? == Stands::Agreeing {
            let left_ms = end_ms.saturating_sub(wire.now_ms());
            if left_ms == 0 {
                return Err(WireError::Quiet.into());
            }
            self.take_in(wire, left_ms)?;
        }
        Ok(())
    }

    /// Sends all of the bytes. [`WireError::Quiet`] means what it does for the
    /// wire ([`Wire::send`]): that one has all of them and keeps what the server
    /// has not taken yet; the connection stands.
    pub fn send(&mut self, wire: &mut dyn Wire, bytes: &[u8]) -> Result<(), TlsError> {
        self.is_behind = false;
        for piece in bytes.chunks(RECORD_BYTES) {
            self.go_on(wire, Some(Job::Send(piece)))?;
        }
        if self.is_behind { Err(WireError::Quiet.into()) } else { Ok(()) }
    }

    /// Receives bytes into `buffer` and says how many. Zero: the server has
    /// said that it was all. Nothing within this many milliseconds is
    /// [`WireError::Quiet`]; the connection stands.
    pub fn receive(&mut self, wire: &mut dyn Wire, buffer: &mut [u8], ms: u64) -> Result<usize, TlsError> {
        let end_ms = wire.now_ms().saturating_add(ms);
        loop {
            let there = &self.plain[self.taken..];
            if !there.is_empty() {
                let count = there.len().min(buffer.len());
                buffer[..count].copy_from_slice(&there[..count]);
                self.taken += count;
                return Ok(count);
            }
            self.plain.clear();
            self.taken = 0;
            if let Some(error) = &self.failed {
                return Err(error.clone());
            }
            if self.ended {
                return Ok(0);
            }
            let left_ms = end_ms.saturating_sub(wire.now_ms());
            self.take_in(wire, left_ms)?;
            // What was in front of a mistake is right, and may be all that
            // somebody waits for. The mistake is told next time.
            if let Err(error) = self.go_on(wire, None)
                && self.plain.is_empty()
            {
                return Err(error);
            }
            // A server can go on for ever with what is no byte for whoever
            // waits here, and he wants to be asked whether to go on.
            if self.plain.is_empty() && !self.ended && wire.now_ms() >= end_ms {
                return Err(WireError::Quiet.into());
            }
        }
    }

    /// Tells the server that nothing more comes.
    pub fn end(&mut self, wire: &mut dyn Wire) -> Result<(), TlsError> {
        self.go_on(wire, Some(Job::End)).map(drop)
    }

    /// Waits for bytes and puts them behind those that have come before.
    fn take_in(&mut self, wire: &mut dyn Wire, ms: u64) -> Result<(), TlsError> {
        let there = self.incoming.len();
        if there >= MOST_KEPT {
            return Err(TlsError::Broken("a message without an end".into()));
        }
        self.incoming.resize(there + PIECE_BYTES, 0);
        let came = wire.receive(&mut self.incoming[there..], ms);
        self.incoming.truncate(there + came.as_ref().map_or(0, |&count| count.min(PIECE_BYTES)));
        // The connection under this one may end in good order. This one has
        // not, unless the server has said so.
        if came? == 0 { Err(TlsError::CutOff) } else { Ok(()) }
    }

    /// Does what there is to do with what has come, and the job, until there is
    /// nothing left but to wait. After an error there is no going on, whatever
    /// it was: half of a record may have been sent, and what has come may have
    /// been read and not been thrown away yet, which `rustls` does not expect.
    fn go_on(&mut self, wire: &mut dyn Wire, job: Option<Job<'_>>) -> Result<Stands, TlsError> {
        if let Some(error) = &self.failed {
            return Err(error.clone());
        }
        let stands = self.work(wire, job);
        self.failed = stands.as_ref().err().cloned();
        stands
    }

    fn work(&mut self, wire: &mut dyn Wire, mut job: Option<Job<'_>>) -> Result<Stands, TlsError> {
        loop {
            let UnbufferedStatus { mut discard, state } = self.tls.process_tls_records(&mut self.incoming);
            let mut stands = None;
            match state {
                Ok(ConnectionState::ReadTraffic(mut traffic)) => {
                    while let Some(record) = traffic.next_record() {
                        let record = record.map_err(broken)?;
                        discard += record.discard;
                        self.plain.extend_from_slice(record.payload);
                    }
                }
                Ok(ConnectionState::EncodeTlsData(mut data)) => {
                    put_behind(&mut self.outgoing, RECORD_BYTES, |room| data.encode(room))?;
                }
                Ok(ConnectionState::TransmitTlsData(data)) => {
                    self.is_behind |= hand_over(wire, &mut self.outgoing)?;
                    data.done();
                }
                Ok(ConnectionState::WriteTraffic(mut traffic)) => {
                    match job.take() {
                        Some(Job::Send(bytes)) => {
                            let room = bytes.len() + BESIDE_BYTES;
                            put_behind(&mut self.outgoing, room, |room| traffic.encrypt(bytes, room))?;
                        }
                        Some(Job::End) => {
                            put_behind(&mut self.outgoing, BESIDE_BYTES, |room| traffic.queue_close_notify(room))?;
                        }
                        None => stands = Some(Stands::Open),
                    }
                    self.is_behind |= hand_over(wire, &mut self.outgoing)?;
                }
                Ok(ConnectionState::BlockedHandshake) => stands = Some(Stands::Agreeing),
                // The server says no more, and may still be told something.
                Ok(ConnectionState::PeerClosed) => {
                    self.ended = true;
                    if self.tls.is_handshaking() {
                        return Err(TlsError::CutOff);
                    }
                }
                Ok(ConnectionState::Closed) => stands = Some(Stands::Open),
                Ok(_) => return Err(TlsError::Broken("a state nobody knows".into())),
                Err(error) => {
                    self.incoming.drain(..discard);
                    self.say_why(wire);
                    return Err(broken(error));
                }
            }
            self.incoming.drain(..discard);
            if let Some(stands) = stands {
                return Ok(stands);
            }
        }
    }

    /// Tells the server why the connection ends, if `rustls` has written it
    /// down. Nothing depends on whether it arrives.
    fn say_why(&mut self, wire: &mut dyn Wire) {
        self.outgoing.clear();
        // What has come has to stay where it is, because `rustls` remembers
        // places in it; and it is only asked once, because after this message
        // it would read on where it has failed before.
        if let Ok(ConnectionState::EncodeTlsData(mut data)) = self.tls.process_tls_records(&mut self.incoming).state
            && put_behind(&mut self.outgoing, BESIDE_BYTES, |room| data.encode(room)).is_ok()
        {
            let _ = wire.send(&self.outgoing);
        }
    }
}

/// Gives the wire what is to be sent, and says whether it has kept some of it for
/// later. That is no mistake: everything goes out in its order.
fn hand_over(wire: &mut dyn Wire, outgoing: &mut Vec<u8>) -> Result<bool, TlsError> {
    // Without a byte, a wire that has kept some would wait until they are taken.
    if outgoing.is_empty() {
        return Ok(false);
    }
    let is_behind = match wire.send(outgoing) {
        Ok(()) => false,
        Err(WireError::Quiet) => true,
        Err(error) => return Err(error.into()),
    };
    outgoing.clear();
    Ok(is_behind)
}

/// Has `write` put bytes behind those that are there. If they do not fit into
/// `room`, it says how much it needs, and gets it.
fn put_behind<E: Room>(
    bytes: &mut Vec<u8>,
    room: usize,
    mut write: impl FnMut(&mut [u8]) -> Result<usize, E>,
) -> Result<(), TlsError> {
    let there = bytes.len();
    bytes.resize(there + room, 0);
    let written = match write(&mut bytes[there..]).map_err(Room::needed) {
        Err(Ok(needed)) => {
            bytes.resize(there + needed, 0);
            write(&mut bytes[there..]).map_err(Room::needed)
        }
        written => written,
    };
    match written {
        Ok(count) => {
            bytes.truncate(there + count);
            Ok(())
        }
        Err(why) => {
            bytes.truncate(there);
            Err(TlsError::Broken(why.err().unwrap_or("a message that never fits").into()))
        }
    }
}

/// An error that may only say that there was too little room.
trait Room {
    /// How much is needed, or what else is wrong.
    fn needed(self) -> Result<usize, &'static str>;
}

impl Room for EncodeError {
    fn needed(self) -> Result<usize, &'static str> {
        match self {
            EncodeError::InsufficientSize(InsufficientSizeError { required_size }) => Ok(required_size),
            EncodeError::AlreadyEncoded => Err("a message that was written before"),
        }
    }
}

impl Room for EncryptError {
    fn needed(self) -> Result<usize, &'static str> {
        match self {
            EncryptError::InsufficientSize(InsufficientSizeError { required_size }) => Ok(required_size),
            EncryptError::EncryptExhausted => Err("too much for one key"),
        }
    }
}

/// What an error of `rustls` means for whoever has asked for a connection. What
/// is wrong with a certificate is not among it: that is kept by the
/// [`Verifier`].
fn broken(error: Error) -> TlsError {
    match error {
        Error::AlertReceived(
            AlertDescription::HandshakeFailure | AlertDescription::ProtocolVersion | AlertDescription::InsufficientSecurity,
        )
        | Error::PeerIncompatible(_) => TlsError::NoCommonGround,
        Error::AlertReceived(reason) => TlsError::Refused(alloc::format!("{reason:?}")),
        // The first byte that comes is not one that any record begins with.
        Error::InvalidMessage(InvalidMessage::InvalidContentType) => TlsError::NotTls,
        Error::FailedToGetRandomBytes => TlsError::NoRandom,
        error => TlsError::Broken(String::from(error.to_string().trim_end_matches('.'))),
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session").field("ended", &self.ended).finish_non_exhaustive()
    }
}

/// The time of this computer when the connection was asked for.
#[derive(Debug)]
struct Clock(Seconds);

impl TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> {
        Some(moment(self.0))
    }
}
