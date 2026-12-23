//! How the two ends of a connection agree on a key: each makes a secret,
//! sends half of what comes of it, and puts the half of the other one to its
//! own secret. Whoever has seen both halves knows nothing.

use alloc::boxed::Box;
use core::fmt;
use core::marker::PhantomData;

use p256::elliptic_curve::ecdh::EphemeralSecret;
use p256::elliptic_curve::sec1::{FromSec1Point, ModulusSize, ToSec1Point};
use p256::elliptic_curve::{AffinePoint, CurveArithmetic, FieldBytesSize, Generate, PublicKey};
use p256::NistP256;
use p384::NistP384;
use rustls::crypto::{ActiveKeyExchange, SharedSecret, SupportedKxGroup};
use rustls::{Error, NamedGroup, PeerMisbehaved};
use x25519_dalek::StaticSecret;

use super::{NoRandom, Numbers, Random};

/// All of them, the first being the one whose half goes to the server before
/// it has said which ones it knows.
pub(super) const fn all<R: Random>() -> &'static [&'static dyn SupportedKxGroup] {
    &[&X25519::<R>(PhantomData), &Nist::<NistP256, R>(PhantomData), &Nist::<NistP384, R>(PhantomData)]
}

fn no_random(_: NoRandom) -> Error {
    Error::FailedToGetRandomBytes
}

/// What the other side sent is no half of a key.
fn no_half() -> Error {
    PeerMisbehaved::InvalidKeyShare.into()
}

struct X25519<R>(PhantomData<R>);

impl<R> fmt::Debug for X25519<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("X25519")
    }
}

impl<R: Random> SupportedKxGroup for X25519<R> {
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let mut secret = [0; 32];
        R::fill(&mut secret).map_err(no_random)?;
        let secret = StaticSecret::from(secret);
        let half = x25519_dalek::PublicKey::from(&secret);
        Ok(Box::new(X25519Begun { secret, half }))
    }

    fn name(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

struct X25519Begun {
    secret: StaticSecret,
    half: x25519_dalek::PublicKey,
}

impl ActiveKeyExchange for X25519Begun {
    fn complete(self: Box<Self>, theirs: &[u8]) -> Result<SharedSecret, Error> {
        let theirs: [u8; 32] = theirs.try_into().map_err(|_| no_half())?;
        let shared = self.secret.diffie_hellman(&theirs.into());
        // There are a few halves with which the same comes out whatever the
        // secret is, so that everybody would know the key. No honest server
        // sends one (RFC 8446, 7.4.2).
        if !shared.was_contributory() {
            return Err(no_half());
        }
        Ok(shared.as_bytes().as_slice().into())
    }

    fn pub_key(&self) -> &[u8] {
        self.half.as_bytes()
    }

    fn group(&self) -> NamedGroup {
        NamedGroup::X25519
    }
}

/// One of the curves of NIST.
struct Nist<C, R>(PhantomData<(C, R)>);

/// What `rustls` calls it.
trait Named {
    const NAME: NamedGroup;
}

impl Named for NistP256 {
    const NAME: NamedGroup = NamedGroup::secp256r1;
}

impl Named for NistP384 {
    const NAME: NamedGroup = NamedGroup::secp384r1;
}

impl<C: Named, R> fmt::Debug for Nist<C, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        C::NAME.fmt(f)
    }
}

impl<C, R> SupportedKxGroup for Nist<C, R>
where
    C: CurveArithmetic + Named,
    AffinePoint<C>: FromSec1Point<C> + ToSec1Point<C>,
    FieldBytesSize<C>: ModulusSize,
    R: Random,
{
    fn start(&self) -> Result<Box<dyn ActiveKeyExchange>, Error> {
        let secret = EphemeralSecret::<C>::try_generate_from_rng(&mut Numbers::<R>(PhantomData)).map_err(no_random)?;
        let half = secret.public_key().to_sec1_point(false).to_bytes();
        Ok(Box::new(NistBegun { secret, half }))
    }

    fn name(&self) -> NamedGroup {
        C::NAME
    }
}

struct NistBegun<C: CurveArithmetic> {
    secret: EphemeralSecret<C>,
    half: Box<[u8]>,
}

impl<C> ActiveKeyExchange for NistBegun<C>
where
    C: CurveArithmetic + Named,
    AffinePoint<C>: FromSec1Point<C> + ToSec1Point<C>,
    FieldBytesSize<C>: ModulusSize,
{
    fn complete(self: Box<Self>, theirs: &[u8]) -> Result<SharedSecret, Error> {
        // It has to be a point of the curve, and written out in full, which is
        // the only form TLS 1.3 has (RFC 8446, 4.2.8.2).
        const IN_FULL: u8 = 4;
        if theirs.first() != Some(&IN_FULL) {
            return Err(no_half());
        }
        let theirs = PublicKey::<C>::from_sec1_bytes(theirs).map_err(|_| no_half())?;
        Ok(self.secret.diffie_hellman(&theirs).raw_secret_bytes().as_slice().into())
    }

    fn pub_key(&self) -> &[u8] {
        &self.half
    }

    fn group(&self) -> NamedGroup {
        C::NAME
    }
}
