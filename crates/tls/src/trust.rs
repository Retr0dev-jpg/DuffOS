//! Who is believed, and whether a server is the one that was called.
//!
//! A certificate says: this key belongs to this name. Whoever signs it vouches
//! for that, and the signer may show a certificate of his own, and so on, up to
//! one whom this computer knows. All of it is looked at by `rustls-webpki`:
//! the signatures, the dates, the names, and whether those on the way are
//! allowed to sign for others. Here is what comes before and after: who is
//! known, that no key on the way is too short, and what is wrong in words that
//! say more than that something is.
//!
//! What a certificate does not say is that it was taken back before its time,
//! because the key was stolen. That is not looked up.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::{verify_server_cert_signed_by_trust_anchor, verify_server_name};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::{DigitallySignedStruct, Error, RootCertStore, SignatureScheme};

use crate::error::{CertificateError, Seconds};
use crate::provider::{LEAST_RSA_BITS, provider, rsa_bits};
use crate::{Once, Random};

mod form;

/// The day the list of those who are trusted was made: 10 November 2026, that
/// of `webpki-roots` 1.0.12. A clock that says an earlier day is wrong, because
/// this program did not exist then.
pub const LIST_MADE: Seconds = 1_794_268_800;

/// Those whose word is taken for who a server is, and the means to check it: what is behind a
/// [`Trust`](crate::Trust).
#[derive(Clone, Debug)]
pub(crate) struct Trusted {
    /// Those who sign for others and whom everybody trusts. They stand in the list without their
    /// days, and are taken out of it when somebody makes a new one.
    roots: RootCertStore,
    /// Those who sign for others and have been added. Whoever has added one may never look there
    /// again, so the days of its certificate are looked at here: `rustls-webpki` believes whom it
    /// is given, whatever the day.
    signers: Vec<Signer>,
    /// Servers that have signed for themselves. Each is believed about itself,
    /// and not about anybody else: whoever has the key of a device at home is
    /// not to be able to be a bank with it. `rustls-webpki` does not look at
    /// that, it takes everybody in `roots` for one who may sign.
    servers: Vec<CertificateDer<'static>>,
    pub(crate) provider: Arc<CryptoProvider>,
}

/// Somebody who signs for others, known by a certificate.
#[derive(Clone, Debug)]
struct Signer {
    /// Nobody but this one.
    known: RootCertStore,
    from: Seconds,
    until: Seconds,
}

impl Signer {
    /// What is wrong with its certificate at that moment.
    fn wrong_at(&self, now: Seconds) -> Option<CertificateError> {
        if now < self.from {
            Some(CertificateError::SignerNotYet { from: self.from, now })
        } else if now > self.until {
            Some(CertificateError::SignerExpired { until: self.until, now })
        } else {
            None
        }
    }
}

impl Trusted {
    /// Nobody is trusted.
    pub(crate) fn nobody<R: Random>() -> Self {
        Self { roots: RootCertStore::empty(), signers: Vec::new(), servers: Vec::new(), provider: Arc::new(provider::<R>()) }
    }

    /// Those whom Mozilla trusts.
    pub(crate) fn mozilla<R: Random>() -> Self {
        let mut trust = Self::nobody::<R>();
        trust.roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        trust
    }

    /// Trusts one more, by a certificate in the form DER.
    pub(crate) fn add(&mut self, certificate: &[u8]) -> Result<(), CertificateError> {
        let certificate = CertificateDer::from(certificate).into_owned();
        if let Some(bits) = short_key(&certificate) {
            return Err(CertificateError::ShortKey { bits });
        }
        if form::may_sign(&certificate) {
            let known = only(&certificate).map_err(|_| CertificateError::Unreadable)?;
            let (from, until) = form::days(&certificate).ok_or(CertificateError::Unreadable)?;
            self.signers.push(Signer { known, from, until });
            return Ok(());
        }
        ParsedCertificate::try_from(&certificate).map_err(|_| CertificateError::Unreadable)?;
        self.servers.push(certificate);
        Ok(())
    }

    /// Everybody whose word counts at that moment.
    fn known_at(&self, now: Seconds) -> Cow<'_, RootCertStore> {
        let mut known = Cow::Borrowed(&self.roots);
        for signer in self.signers.iter().filter(|signer| signer.wrong_at(now).is_none()) {
            known.to_mut().roots.extend_from_slice(&signer.known.roots);
        }
        known
    }
}

/// Nobody but whoever this certificate belongs to.
fn only(certificate: &CertificateDer<'_>) -> Result<RootCertStore, Error> {
    let mut one = RootCertStore::empty();
    one.add(certificate.clone().into_owned())?;
    Ok(one)
}

/// How many bits the key of a certificate has, if they are too few.
fn short_key(certificate: &CertificateDer<'_>) -> Option<usize> {
    let key = ParsedCertificate::try_from(certificate).ok()?.subject_public_key_info();
    rsa_bits(&key).filter(|&bits| bits < LEAST_RSA_BITS)
}

fn what_is_wrong(error: Error, host: &str) -> CertificateError {
    use rustls::CertificateError as Found;

    let Error::InvalidCertificate(error) = error else {
        return CertificateError::Unfit;
    };
    match error {
        Found::UnknownIssuer => CertificateError::NotTrusted,
        Found::NotValidForNameContext { presented, .. } => {
            let names = presented.iter().filter_map(|name| plain_name(name)).map(String::from).collect();
            CertificateError::WrongName { server: host.into(), names }
        }
        Found::ExpiredContext { time, not_after } => {
            CertificateError::Expired { until: not_after.as_secs(), now: time.as_secs() }
        }
        Found::NotValidYetContext { time, not_before } => {
            CertificateError::NotYet { from: not_before.as_secs(), now: time.as_secs() }
        }
        Found::InvalidPurpose | Found::InvalidPurposeContext { .. } => CertificateError::WrongPurpose,
        Found::BadSignature => CertificateError::WrongSignature,
        Found::BadEncoding => CertificateError::Unreadable,
        _ => CertificateError::Unfit,
    }
}

/// The name in what is said about one of a certificate: `DnsName("a.lab")` or
/// `IpAddress(10.77.0.1)`. Whoever made the certificate chose it, so only one
/// that can be a name is repeated.
fn plain_name(said: &str) -> Option<&str> {
    let (_, inside) = said.strip_suffix(')')?.split_once('(')?;
    let name = inside.trim_matches('"');
    let plain = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"*.-_:".contains(&byte));
    plain.then_some(name)
}

/// Looks at the certificate of one server, when `rustls` has it, and keeps what
/// is wrong with it.
#[derive(Debug)]
pub(crate) struct Verifier {
    trust: Arc<Trusted>,
    /// The server that was called, as it was typed.
    host: String,
    pub(crate) wrong: Once<CertificateError>,
}

impl Verifier {
    pub(crate) fn new(trust: Arc<Trusted>, host: &str) -> Self {
        Self { trust, host: host.into(), wrong: Once::new() }
    }

    /// Looks whether `leaf` is the certificate of the server that was called
    /// and can be believed. `others` are those that the server has sent with it, in
    /// any order: TLS 1.3 allows that, and many servers do it (RFC 8446,
    /// 4.4.2).
    fn look_at(
        &self,
        leaf: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        now: UnixTime,
    ) -> Result<(), CertificateError> {
        let is_for_it = |certificate: &CertificateDer<'_>| {
            ParsedCertificate::try_from(certificate).is_ok_and(|certificate| verify_server_name(&certificate, name).is_ok())
        };
        let own = ParsedCertificate::try_from(leaf).map_err(|_| CertificateError::Unreadable)?;
        let algorithms = self.trust.provider.signature_verification_algorithms.all;
        let looked_at = verify_server_cert_signed_by_trust_anchor(&own, &self.trust.known_at(now.as_secs()), others, now, algorithms)
            .or_else(|error| {
                if !self.trust.servers.contains(leaf) {
                    return Err(error);
                }
                verify_server_cert_signed_by_trust_anchor(&own, &only(leaf)?, &[], now, algorithms)
            })
            .and_then(|()| verify_server_name(&own, name));
        match looked_at {
            Ok(()) => short_key(leaf).map_or(Ok(()), |bits| Err(CertificateError::ShortKey { bits })),
            // What is wrong with the first one says nothing if it is the wrong
            // one.
            Err(_) if !is_for_it(leaf) && others.iter().any(is_for_it) => Err(CertificateError::WrongOrder),
            Err(error) => Err(match what_is_wrong(error, &self.host) {
                CertificateError::NotTrusted if let Some(wrong) = self.signer_out_of_date(&own, others, now) => wrong,
                // A signature of such a key does not count, so to whoever
                // looks for a way up it seems to be wrong or not there.
                CertificateError::NotTrusted | CertificateError::WrongSignature
                    if let Some(bits) = core::iter::once(leaf).chain(others).find_map(short_key) =>
                {
                    CertificateError::ShortKey { bits }
                }
                CertificateError::Unfit if self.is_unfit_alone(&own, leaf, now) => CertificateError::ForSigning,
                error => error,
            }),
        }
    }
}

impl Verifier {
    /// What is wrong with somebody whom this computer knows, who has signed for the server, and whose
    /// own certificate is not good at that moment.
    fn signer_out_of_date(
        &self,
        own: &ParsedCertificate<'_>,
        others: &[CertificateDer<'_>],
        now: UnixTime,
    ) -> Option<CertificateError> {
        let algorithms = self.trust.provider.signature_verification_algorithms.all;
        self.trust.signers.iter().find_map(|signer| {
            let wrong = signer.wrong_at(now.as_secs())?;
            let is_its_signer =
                verify_server_cert_signed_by_trust_anchor(own, &signer.known, others, now, algorithms).is_ok();
            is_its_signer.then_some(wrong)
        })
    }

    /// Whether what rules a certificate out is in itself, and not in those on
    /// the way up. `rustls` does not say what it is; with its dates in order
    /// and a use that servers have, it is that it may sign for others.
    fn is_unfit_alone(&self, own: &ParsedCertificate<'_>, leaf: &CertificateDer<'_>, now: UnixTime) -> bool {
        // As if it were known and had signed itself, so that nobody else is
        // looked at.
        let algorithms = self.trust.provider.signature_verification_algorithms.all;
        only(leaf).is_ok_and(|alone| {
            verify_server_cert_signed_by_trust_anchor(own, &alone, &[], now, algorithms)
                .is_err_and(|error| what_is_wrong(error, &self.host) == CertificateError::Unfit)
        })
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        leaf: &CertificateDer<'_>,
        others: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        _: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        use rustls::CertificateError as Told;

        let wrong = match self.look_at(leaf, others, name, now) {
            Ok(()) => return Ok(ServerCertVerified::assertion()),
            Err(wrong) => wrong,
        };
        // What the server is told of it.
        let told = match &wrong {
            CertificateError::NotTrusted
            | CertificateError::SignerExpired { .. }
            | CertificateError::SignerNotYet { .. } => Told::UnknownIssuer,
            CertificateError::Expired { .. } => Told::Expired,
            CertificateError::NotYet { .. } => Told::NotValidYet,
            CertificateError::WrongSignature => Told::BadSignature,
            CertificateError::WrongName { .. } | CertificateError::WrongOrder => Told::NotValidForName,
            CertificateError::WrongPurpose | CertificateError::ForSigning => Told::InvalidPurpose,
            CertificateError::Unreadable => Told::BadEncoding,
            CertificateError::ShortKey { .. } | CertificateError::Unfit => Told::ApplicationVerificationFailure,
        };
        let _ = self.wrong.set(Box::new(wrong));
        Err(told.into())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, certificate, signature, &self.trust.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, certificate, signature, &self.trust.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.trust.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A moment, as `rustls` counts it.
pub(crate) fn moment(seconds: Seconds) -> UnixTime {
    UnixTime::since_unix_epoch(Duration::from_secs(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NoRandom;

    struct Nothing;

    impl Random for Nothing {
        fn fill(_: &mut [u8]) -> Result<(), NoRandom> {
            Err(NoRandom)
        }
    }

    macro_rules! file {
        ($name:literal) => {
            include_bytes!(concat!("../../../tests/certificates/", $name, ".der"))
        };
    }

    /// 22 December 2026, 12:00.
    const NOW: Seconds = 1_797_940_800;

    #[test]
    fn a_certificate_with_a_byte_changed_is_never_believed() {
        let mut trust = Trusted::nobody::<Nothing>();
        trust.add(file!("root")).unwrap();
        trust.add(file!("homemade")).unwrap();
        let verifier = Verifier::new(Arc::new(trust), "files.lab");
        let name = ServerName::try_from("files.lab").unwrap();
        let look = |leaf: &[u8], others: &[&[u8]]| {
            let others: Vec<_> = others.iter().map(|&bytes| CertificateDer::from(bytes)).collect();
            verifier.look_at(&CertificateDer::from(leaf), &others, &name, moment(NOW))
        };
        let chains: [&[&[u8]]; 4] = [
            &[file!("good"), file!("middle")],
            &[file!("good-rsa2048")],
            &[file!("homemade")],
            &[file!("short-signer"), file!("weak-middle")],
        ];
        for chain in chains {
            let before = look(chain[0], &chain[1..]);
            assert_eq!(before.is_ok(), chain.len() == 1 || chain[1] == file!("middle"));
            for (which, whole) in chain.iter().enumerate() {
                for at in 0..whole.len() {
                    for change in [1, 0x80, 0xFF] {
                        let mut changed = whole.to_vec();
                        changed[at] ^= change;
                        let mut chain = chain.to_vec();
                        chain[which] = &changed;
                        assert!(look(chain[0], &chain[1..]).is_err(), "byte {at} of {which}");
                        // Whoever has put it into the folder believes it,
                        // whatever it says; it only has to do no harm.
                        let _ = Trusted::nobody::<Nothing>().add(&changed);
                    }
                }
            }
        }
    }
}
