//! One encrypted connection from the inside: what goes in and what comes out.
//!
//! `rustls` neither sends nor receives. It is handed what has come, and says
//! what is to be sent, or what was hidden in it. Nor does this: what is to be
//! sent waits here until somebody takes it.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use rustls::client::{ClientConfig, Resumption, UnbufferedClientConnection};
use rustls::pki_types::{ServerName, UnixTime};
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, InsufficientSizeError, UnbufferedStatus};
use rustls::version::{TLS12, TLS13};
use rustls::{AlertDescription, Error, InvalidMessage};

use crate::error::{CertificateError, Seconds, TlsError};
use crate::library::Stands;
use crate::trust::{LIST_MADE, Trusted, Verifier, moment};

/// Room for this much is made for a message before it is known how long it is: as much as one
/// record holds.
const RECORD_BYTES: usize = 16 * 1024;
/// What a record has beside that, in every version and with every cipher.
const BESIDE_BYTES: usize = 64;
/// The most that is kept of what has come and cannot be read yet, because more
/// of it has to come: no record is longer than 16 KiB and a few bytes, but the
/// certificates of a server have to be there all at once.
const MOST_KEPT: usize = 128 * 1024;

/// Bytes that somebody takes piece by piece.
#[derive(Default)]
struct Waiting {
    bytes: Vec<u8>,
    taken: usize,
}

impl Waiting {
    /// Moves as many of them into `room` as fit there, and says how many.
    fn take(&mut self, room: &mut [u8]) -> usize {
        let there = &self.bytes[self.taken..];
        let count = there.len().min(room.len());
        room[..count].copy_from_slice(&there[..count]);
        self.taken += count;
        if self.taken == self.bytes.len() {
            self.bytes.clear();
            self.taken = 0;
        }
        count
    }
}

/// One end of an encrypted connection.
pub(crate) struct Engine {
    /// None if it was clear at once that nothing would come of it.
    talk: Option<Talk>,
    /// What is to be sent.
    outgoing: Waiting,
    /// What was hidden in what has come.
    plain: Waiting,
    /// The two have agreed.
    agreed: bool,
    /// The server has said that nothing more comes.
    ended: bool,
    /// One of the two has broken the rules, and there is no going on.
    failed: Option<TlsError>,
}

struct Talk {
    tls: UnbufferedClientConnection,
    /// Keeps what is wrong with the certificates.
    verifier: Arc<Verifier>,
    /// What has come and was not read yet.
    incoming: Vec<u8>,
}

/// What `rustls` is to do as soon as it can.
enum Job<'a> {
    Send(&'a [u8]),
    /// Tell the server that nothing more comes.
    End,
}

impl Talk {
    fn new(trusted: &Arc<Trusted>, host: &str, utc: Seconds) -> Result<Self, TlsError> {
        if utc < LIST_MADE {
            return Err(TlsError::Clock(utc));
        }
        // One of IPv6 has brackets in an address on the web, and none in a
        // certificate.
        let name = ServerName::try_from(host.trim_matches(['[', ']']).to_string())
            .map_err(|_| CertificateError::WrongName { server: host.into(), names: Vec::new() })?;
        let verifier = Arc::new(Verifier::new(trusted.clone(), host));
        // The only way to say who looks at the certificates is called
        // dangerous, because it could be somebody who does not look. This one
        // does (`trust.rs`), and there is no other in this crate.
        let mut config = ClientConfig::builder_with_details(trusted.provider.clone(), Arc::new(Clock(utc)))
            .with_protocol_versions(&[&TLS13, &TLS12])
            .map_err(broken)?
            .dangerous()
            .with_custom_certificate_verifier(verifier.clone())
            .with_no_client_auth();
        // Every connection is a new one: a server could tell by an old one
        // who it is that comes back.
        config.resumption = Resumption::disabled();
        let tls = UnbufferedClientConnection::new(Arc::new(config), name).map_err(broken)?;
        Ok(Self { tls, verifier, incoming: Vec::new() })
    }
}

impl Engine {
    /// Begins a connection to `host`, a name or an address. `utc` is the time this computer
    /// says it is, for the dates of the certificates.
    pub(crate) fn new(trusted: &Arc<Trusted>, host: &str, utc: Seconds) -> Self {
        let (talk, failed) = match Talk::new(trusted, host, utc) {
            Ok(talk) => (Some(talk), None),
            Err(error) => (None, Some(error)),
        };
        let mut engine = Self {
            talk,
            outgoing: Waiting::default(),
            plain: Waiting::default(),
            agreed: false,
            ended: false,
            failed,
        };
        engine.go_on(None);
        engine
    }

    pub(crate) fn state(&self) -> Stands {
        match self {
            Self { failed: Some(_), .. } => Stands::Failed,
            Self { ended: true, .. } => Stands::Ended,
            Self { agreed: true, .. } => Stands::Open,
            _ => Stands::Agreeing,
        }
    }

    /// Why there is no going on, if there is none.
    pub(crate) fn failed(&self) -> Option<&TlsError> {
        self.failed.as_ref()
    }

    /// Takes what has come from the server.
    pub(crate) fn give(&mut self, bytes: &[u8]) {
        let Some(talk) = &mut self.talk else { return };
        if talk.incoming.len() >= MOST_KEPT {
            self.failed.get_or_insert(TlsError::Broken("a message without an end".into()));
        } else {
            talk.incoming.extend_from_slice(bytes);
            self.go_on(None);
        }
    }

    /// Writes down what is to be sent to the server next.
    pub(crate) fn take(&mut self, room: &mut [u8]) -> usize {
        self.outgoing.take(room)
    }

    /// Encrypts something for the server, in pieces as large as a record.
    pub(crate) fn write(&mut self, bytes: &[u8]) {
        for piece in bytes.chunks(RECORD_BYTES) {
            self.go_on(Some(Job::Send(piece)));
        }
    }

    /// Writes down what the server has said.
    pub(crate) fn read(&mut self, room: &mut [u8]) -> usize {
        self.plain.take(room)
    }

    /// The server is to be told that nothing more comes.
    pub(crate) fn end(&mut self) {
        self.go_on(Some(Job::End));
    }

    /// Does what there is to do with what has come, and the job, until there is
    /// nothing left but to wait. After an error there is no going on, whatever
    /// it was: what has come may have been read and not been thrown away yet,
    /// which `rustls` does not expect.
    fn go_on(&mut self, job: Option<Job<'_>>) {
        if self.failed.is_none()
            && let Some(talk) = &mut self.talk
            && let Err(error) = talk.work(job, &mut self.outgoing.bytes, &mut self.plain.bytes, &mut self.agreed, &mut self.ended)
        {
            self.failed = Some(talk.verifier.wrong.get().map_or(error, |wrong| wrong.clone().into()));
        }
    }
}

impl Talk {
    fn work(
        &mut self,
        mut job: Option<Job<'_>>,
        outgoing: &mut Vec<u8>,
        plain: &mut Vec<u8>,
        agreed: &mut bool,
        ended: &mut bool,
    ) -> Result<(), TlsError> {
        loop {
            let UnbufferedStatus { mut discard, state } = self.tls.process_tls_records(&mut self.incoming);
            let mut is_done = false;
            match state {
                Ok(ConnectionState::ReadTraffic(mut traffic)) => {
                    while let Some(record) = traffic.next_record() {
                        let record = record.map_err(broken)?;
                        discard += record.discard;
                        plain.extend_from_slice(record.payload);
                    }
                }
                Ok(ConnectionState::EncodeTlsData(mut data)) => {
                    put_behind(outgoing, RECORD_BYTES, |room| data.encode(room))?;
                }
                // Whoever has this connection sends what is there before he does anything else.
                Ok(ConnectionState::TransmitTlsData(data)) => data.done(),
                Ok(ConnectionState::WriteTraffic(mut traffic)) => {
                    *agreed = true;
                    match job.take() {
                        Some(Job::Send(bytes)) => {
                            put_behind(outgoing, bytes.len() + BESIDE_BYTES, |room| traffic.encrypt(bytes, room))?;
                        }
                        Some(Job::End) => put_behind(outgoing, BESIDE_BYTES, |room| traffic.queue_close_notify(room))?,
                        None => is_done = true,
                    }
                }
                Ok(ConnectionState::BlockedHandshake) => is_done = true,
                // The server says no more, and may still be told something.
                Ok(ConnectionState::PeerClosed) => {
                    *ended = true;
                    if self.tls.is_handshaking() {
                        return Err(TlsError::CutOff);
                    }
                }
                Ok(ConnectionState::Closed) => is_done = true,
                Ok(_) => return Err(TlsError::Broken("a state nobody knows".into())),
                Err(error) => {
                    self.incoming.drain(..discard);
                    self.say_why(outgoing);
                    return Err(broken(error));
                }
            }
            self.incoming.drain(..discard);
            if is_done {
                return Ok(());
            }
        }
    }

    /// Writes down for the server why the connection ends, if `rustls` knows words for it.
    fn say_why(&mut self, outgoing: &mut Vec<u8>) {
        // What has come has to stay where it is, because `rustls` remembers
        // places in it; and it is only asked once, because after this message
        // it would read on where it has failed before.
        if let Ok(ConnectionState::EncodeTlsData(mut data)) = self.tls.process_tls_records(&mut self.incoming).state {
            // Without room for it the server is told nothing, and that changes nothing.
            let _ = put_behind(outgoing, BESIDE_BYTES, |room| data.encode(room));
        }
    }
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

/// The time of this computer when the connection was asked for.
#[derive(Debug)]
struct Clock(Seconds);

impl TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> {
        Some(moment(self.0))
    }
}
