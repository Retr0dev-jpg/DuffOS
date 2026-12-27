//! The other end of an encrypted connection: a server with a certificate that
//! is good, or wrong in one of the ways a certificate can be wrong.
//!
//! The lab of the scenarios answers with it on the port of HTTPS. The tests of
//! `crates/tls` take the same file in, so that what a scenario meets is what
//! was tried there first. It knows nothing of the lab.
//!
//! The protocol is that of `rustls`, as in the system. The cryptography is that
//! of the crate `rustls-rustcrypto`, which the system does not use, and which
//! says of itself that it is not finished: for a server that shows the
//! certificates of a test it is good enough.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, UnixTime};
use rustls::server::UnbufferedServerConnection;
use rustls::time_provider::TimeProvider;
use rustls::unbuffered::{ConnectionState, EncodeError, EncryptError, UnbufferedStatus};
use rustls::{ServerConfig, SupportedProtocolVersion};

/// What a server shows, and the key to it.
#[derive(Debug, PartialEq, Eq)]
pub struct Shown {
    /// What a scenario calls it.
    pub name: &'static str,
    /// Its certificates, in the order in which they are sent.
    certificates: &'static [&'static [u8]],
    key: &'static [u8],
}

/// A file of `tests/certificates`; `make.sh` beside them says what each is.
macro_rules! file {
    ($name:literal) => {
        include_bytes!(concat!("../../tests/certificates/", $name, ".der"))
    };
}

/// All that a server can show. The root itself is never sent: whoever trusts
/// it has it.
pub const ALL: &[Shown] = &[
    Shown { name: "good", certificates: &[file!("good"), file!("middle")], key: file!("p256.key") },
    Shown { name: "good-p384", certificates: &[file!("good-p384"), file!("middle")], key: file!("p384.key") },
    Shown { name: "good-rsa2048", certificates: &[file!("good-rsa2048")], key: file!("rsa2048.key") },
    Shown { name: "good-rsa4096", certificates: &[file!("good-rsa4096")], key: file!("rsa4096.key") },
    Shown { name: "good-address", certificates: &[file!("good-address"), file!("middle")], key: file!("p256.key") },
    Shown { name: "good-star", certificates: &[file!("good-star"), file!("middle")], key: file!("p256.key") },
    Shown { name: "expired", certificates: &[file!("expired"), file!("middle")], key: file!("p256.key") },
    Shown { name: "notyet", certificates: &[file!("notyet"), file!("middle")], key: file!("p256.key") },
    Shown { name: "under-past", certificates: &[file!("under-past")], key: file!("p256.key") },
    Shown { name: "under-coming", certificates: &[file!("under-coming")], key: file!("p256.key") },
    Shown { name: "othername", certificates: &[file!("othername"), file!("middle")], key: file!("p256.key") },
    Shown { name: "client", certificates: &[file!("client"), file!("middle")], key: file!("p256.key") },
    Shown { name: "unknown", certificates: &[file!("unknown"), file!("stranger")], key: file!("p256.key") },
    // Whoever has signed it is not sent along.
    Shown { name: "alone", certificates: &[file!("good")], key: file!("p256.key") },
    Shown { name: "selfmade", certificates: &[file!("selfmade")], key: file!("p256.key") },
    Shown { name: "homemade", certificates: &[file!("homemade")], key: file!("p256.key") },
    Shown { name: "neighbour", certificates: &[file!("neighbour")], key: file!("p384.key") },
    Shown { name: "cheat", certificates: &[file!("cheat"), file!("good"), file!("middle")], key: file!("p384.key") },
    Shown { name: "short", certificates: &[file!("short")], key: file!("rsa1536.key") },
    Shown { name: "short-signer", certificates: &[file!("short-signer"), file!("weak-middle")], key: file!("p256.key") },
    Shown { name: "sha1", certificates: &[file!("sha1")], key: file!("p256.key") },
    Shown { name: "wrongorder", certificates: &[file!("middle"), file!("good")], key: file!("p256.key") },
];

impl Shown {
    pub fn named(name: &str) -> Option<&'static Shown> {
        ALL.iter().find(|shown| shown.name == name)
    }
}

/// How the server of a connection behaves.
pub fn config(shown: &Shown, versions: &[&'static SupportedProtocolVersion]) -> Result<ServerConfig, rustls::Error> {
    config_with(rustls_rustcrypto::provider(), shown, versions)
}

/// The same, with a choice of ciphers and curves.
pub fn config_with(
    provider: rustls::crypto::CryptoProvider,
    shown: &Shown,
    versions: &[&'static SupportedProtocolVersion],
) -> Result<ServerConfig, rustls::Error> {
    let certificates = shown.certificates.iter().map(|bytes| CertificateDer::from(*bytes)).collect();
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(shown.key));
    ServerConfig::builder_with_details(Arc::new(provider), Arc::new(Now))
        .with_protocol_versions(versions)?
        .with_no_client_auth()
        .with_single_cert(certificates, key)
}

/// The time of this computer. The server needs it for nothing it is used for
/// here.
#[derive(Debug)]
struct Now;

impl TimeProvider for Now {
    fn current_time(&self) -> Option<UnixTime> {
        Some(UnixTime::since_unix_epoch(SystemTime::now().duration_since(UNIX_EPOCH).ok()?))
    }
}

/// The end of a connection at which the server is.
pub struct Server {
    tls: UnbufferedServerConnection,
    /// What has come and was not read yet.
    incoming: Vec<u8>,
    /// What goes to the other end next, encrypted.
    pub outgoing: Vec<u8>,
    /// The two have agreed on a key.
    pub agreed: bool,
    /// The other end has said that nothing more comes.
    pub ended: bool,
}

/// What a server has to say.
enum Job<'a> {
    Send(&'a [u8]),
    End,
}

impl Server {
    pub fn new(config: Arc<ServerConfig>) -> Result<Self, rustls::Error> {
        Ok(Self {
            tls: UnbufferedServerConnection::new(config)?,
            incoming: Vec::new(),
            outgoing: Vec::new(),
            agreed: false,
            ended: false,
        })
    }

    /// Which version and which cipher the two have agreed on, in the names of
    /// `rustls`: "TLSv1_3, TLS13_AES_128_GCM_SHA256".
    pub fn agreement(&self) -> Option<String> {
        let (version, suite) = (self.tls.protocol_version()?, self.tls.negotiated_cipher_suite()?);
        Some(format!("{version:?}, {:?}", suite.suite()))
    }

    /// Takes what has come from the other end and says what was hidden in it.
    /// An error is what the server has against the other end, or the other
    /// way round; what is to be said about it is in `outgoing`.
    pub fn take(&mut self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        self.incoming.extend_from_slice(bytes);
        self.go_on(None)
    }

    /// Hides bytes for the other end.
    pub fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        bytes.chunks(16 * 1024).try_for_each(|piece| self.go_on(Some(Job::Send(piece))).map(drop))
    }

    /// Says that nothing more comes.
    pub fn end(&mut self) -> Result<(), String> {
        self.go_on(Some(Job::End)).map(drop)
    }

    fn go_on(&mut self, mut job: Option<Job<'_>>) -> Result<Vec<u8>, String> {
        /// More than any one message of a server with these certificates.
        const ROOM: usize = 32 * 1024;
        let mut plain = Vec::new();
        let mut room = vec![0; ROOM];
        loop {
            let UnbufferedStatus { mut discard, state } = self.tls.process_tls_records(&mut self.incoming);
            let mut waits = false;
            let mut written = 0;
            match state {
                Ok(ConnectionState::ReadTraffic(mut traffic)) => {
                    while let Some(record) = traffic.next_record() {
                        let record = record.map_err(|error| error.to_string())?;
                        discard += record.discard;
                        plain.extend_from_slice(record.payload);
                    }
                }
                Ok(ConnectionState::EncodeTlsData(mut data)) => {
                    written = data.encode(&mut room).map_err(|error: EncodeError| error.to_string())?;
                }
                // What is in `outgoing` is as good as sent.
                Ok(ConnectionState::TransmitTlsData(data)) => data.done(),
                Ok(ConnectionState::WriteTraffic(mut traffic)) => {
                    self.agreed = true;
                    let put = match job.take() {
                        Some(Job::Send(bytes)) => traffic.encrypt(bytes, &mut room),
                        Some(Job::End) => traffic.queue_close_notify(&mut room),
                        None => {
                            waits = true;
                            Ok(0)
                        }
                    };
                    written = put.map_err(|error: EncryptError| error.to_string())?;
                }
                Ok(ConnectionState::PeerClosed) => self.ended = true,
                Ok(ConnectionState::Closed | ConnectionState::BlockedHandshake) => waits = true,
                Ok(other) => return Err(format!("a state nobody knows: {other:?}")),
                Err(error) => {
                    self.incoming.drain(..discard);
                    self.say_why(&mut room);
                    return Err(error.to_string());
                }
            }
            self.outgoing.extend_from_slice(&room[..written]);
            self.incoming.drain(..discard);
            if waits {
                return Ok(plain);
            }
        }
    }

    /// Puts into `outgoing` what the other end is to know about an error.
    fn say_why(&mut self, room: &mut [u8]) {
        if let Ok(ConnectionState::EncodeTlsData(mut data)) = self.tls.process_tls_records(&mut self.incoming).state {
            let written = data.encode(room).unwrap_or(0);
            self.outgoing.extend_from_slice(&room[..written]);
        }
    }
}
