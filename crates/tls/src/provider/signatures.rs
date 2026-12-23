//! Checking a signature: those under certificates, and the one with which a
//! server shows that the certificate it sends is its own.

use rsa::pkcs1::{DecodeRsaPublicKey, RsaPublicKeyRef};
use rsa::pkcs8::SubjectPublicKeyInfoRef;
use rsa::pkcs8::der::Decode;
use rsa::signature::Verifier;
use rsa::signature::hazmat::PrehashVerifier;
use rsa::traits::PublicKeyParts;
use rsa::{PublicKey, pkcs1v15, pss};
use rustls::SignatureScheme;
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{AlgorithmIdentifier, InvalidSignature, SignatureVerificationAlgorithm, alg_id};
use sha2::digest::Digest;
use sha2::{Sha256, Sha384, Sha512};

/// An RSA key with fewer bits is not believed. One of 1024 bits can be broken
/// by whoever has the money, and those who sign certificates for the web have
/// taken none since 2014.
pub(crate) const LEAST_RSA_BITS: usize = 2048;

/// All that is known. Which sum goes with which curve is not said by TLS 1.2,
/// so there each of a row is tried; TLS 1.3 takes the first one.
pub(super) static ALGORITHMS: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: &[
        &P256_SHA256,
        &P256_SHA384,
        &P384_SHA256,
        &P384_SHA384,
        &PSS_SHA256,
        &PSS_SHA384,
        &PSS_SHA512,
        &PKCS1_SHA256,
        &PKCS1_SHA384,
        &PKCS1_SHA512,
    ],
    mapping: &[
        (SignatureScheme::ECDSA_NISTP256_SHA256, &[&P256_SHA256, &P384_SHA256]),
        (SignatureScheme::ECDSA_NISTP384_SHA384, &[&P384_SHA384, &P256_SHA384]),
        (SignatureScheme::RSA_PSS_SHA256, &[&PSS_SHA256]),
        (SignatureScheme::RSA_PSS_SHA384, &[&PSS_SHA384]),
        (SignatureScheme::RSA_PSS_SHA512, &[&PSS_SHA512]),
        (SignatureScheme::RSA_PKCS1_SHA256, &[&PKCS1_SHA256]),
        (SignatureScheme::RSA_PKCS1_SHA384, &[&PKCS1_SHA384]),
        (SignatureScheme::RSA_PKCS1_SHA512, &[&PKCS1_SHA512]),
    ],
};

const P256_SHA256: Ecdsa = Ecdsa { curve: Curve::P256, sum: Sum::Sha256 };
const P256_SHA384: Ecdsa = Ecdsa { curve: Curve::P256, sum: Sum::Sha384 };
const P384_SHA256: Ecdsa = Ecdsa { curve: Curve::P384, sum: Sum::Sha256 };
const P384_SHA384: Ecdsa = Ecdsa { curve: Curve::P384, sum: Sum::Sha384 };
const PSS_SHA256: Rsa = Rsa { form: Form::Pss, sum: Sum::Sha256 };
const PSS_SHA384: Rsa = Rsa { form: Form::Pss, sum: Sum::Sha384 };
const PSS_SHA512: Rsa = Rsa { form: Form::Pss, sum: Sum::Sha512 };
const PKCS1_SHA256: Rsa = Rsa { form: Form::Pkcs1, sum: Sum::Sha256 };
const PKCS1_SHA384: Rsa = Rsa { form: Form::Pkcs1, sum: Sum::Sha384 };
const PKCS1_SHA512: Rsa = Rsa { form: Form::Pkcs1, sum: Sum::Sha512 };

/// What is signed is this sum over the message.
#[derive(Clone, Copy, Debug)]
enum Sum {
    Sha256,
    Sha384,
    Sha512,
}

/// How an RSA signature is put around the sum: the way there has always been,
/// and the one that is mixed with chance.
#[derive(Clone, Copy, Debug)]
enum Form {
    Pkcs1,
    Pss,
}

#[derive(Debug)]
struct Rsa {
    form: Form,
    sum: Sum,
}

impl SignatureVerificationAlgorithm for Rsa {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        alg_id::RSA_ENCRYPTION
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        match (self.form, self.sum) {
            (Form::Pkcs1, Sum::Sha256) => alg_id::RSA_PKCS1_SHA256,
            (Form::Pkcs1, Sum::Sha384) => alg_id::RSA_PKCS1_SHA384,
            (Form::Pkcs1, Sum::Sha512) => alg_id::RSA_PKCS1_SHA512,
            (Form::Pss, Sum::Sha256) => alg_id::RSA_PSS_SHA256,
            (Form::Pss, Sum::Sha384) => alg_id::RSA_PSS_SHA384,
            (Form::Pss, Sum::Sha512) => alg_id::RSA_PSS_SHA512,
        }
    }

    fn verify_signature(&self, key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), InvalidSignature> {
        // The crate takes no key of more than 8192 bits: with one that has no
        // end a server could keep a computer busy.
        let key = PublicKey::from_pkcs1_der(key).map_err(|_| InvalidSignature)?;
        if key.n().bit_width() < LEAST_RSA_BITS as u32 {
            return Err(InvalidSignature);
        }
        let checked = match self.form {
            Form::Pkcs1 => pkcs1v15::Signature::try_from(signature).and_then(|signature| match self.sum {
                Sum::Sha256 => pkcs1v15::VerifyingKey::<Sha256>::new(key).verify(message, &signature),
                Sum::Sha384 => pkcs1v15::VerifyingKey::<Sha384>::new(key).verify(message, &signature),
                Sum::Sha512 => pkcs1v15::VerifyingKey::<Sha512>::new(key).verify(message, &signature),
            }),
            Form::Pss => pss::Signature::try_from(signature).and_then(|signature| match self.sum {
                Sum::Sha256 => pss::VerifyingKey::<Sha256>::new(key).verify(message, &signature),
                Sum::Sha384 => pss::VerifyingKey::<Sha384>::new(key).verify(message, &signature),
                Sum::Sha512 => pss::VerifyingKey::<Sha512>::new(key).verify(message, &signature),
            }),
        };
        checked.map_err(|_| InvalidSignature)
    }
}

/// How many bits a key has, if it is one of RSA: `key` is what a certificate
/// says about it (a `SubjectPublicKeyInfo`).
pub(crate) fn rsa_bits(key: &[u8]) -> Option<usize> {
    let key = SubjectPublicKeyInfoRef::from_der(key).ok()?;
    let is_rsa = key.algorithm.oid == rsa::pkcs1::ALGORITHM_OID;
    let numbers = RsaPublicKeyRef::from_der(key.subject_public_key.as_bytes()?).ok().filter(|_| is_rsa)?;
    let product = numbers.modulus.as_bytes();
    let unused = product.first()?.leading_zeros() as usize;
    Some(product.len() * 8 - unused)
}

#[derive(Clone, Copy, Debug)]
enum Curve {
    P256,
    P384,
}

#[derive(Debug)]
struct Ecdsa {
    curve: Curve,
    sum: Sum,
}

impl SignatureVerificationAlgorithm for Ecdsa {
    fn public_key_alg_id(&self) -> AlgorithmIdentifier {
        match self.curve {
            Curve::P256 => alg_id::ECDSA_P256,
            Curve::P384 => alg_id::ECDSA_P384,
        }
    }

    fn signature_alg_id(&self) -> AlgorithmIdentifier {
        match self.sum {
            Sum::Sha256 => alg_id::ECDSA_SHA256,
            Sum::Sha384 => alg_id::ECDSA_SHA384,
            Sum::Sha512 => alg_id::ECDSA_SHA512,
        }
    }

    fn verify_signature(&self, key: &[u8], message: &[u8], signature: &[u8]) -> Result<(), InvalidSignature> {
        let mut sum = [0; 64];
        let length = match self.sum {
            Sum::Sha256 => write(&mut sum, &Sha256::digest(message)),
            Sum::Sha384 => write(&mut sum, &Sha384::digest(message)),
            Sum::Sha512 => write(&mut sum, &Sha512::digest(message)),
        };
        let sum = &sum[..length];
        let checked = match self.curve {
            Curve::P256 => p256::ecdsa::Signature::from_der(signature)
                .and_then(|signature| p256::ecdsa::VerifyingKey::from_sec1_bytes(key)?.verify_prehash(sum, &signature)),
            Curve::P384 => p384::ecdsa::Signature::from_der(signature)
                .and_then(|signature| p384::ecdsa::VerifyingKey::from_sec1_bytes(key)?.verify_prehash(sum, &signature)),
        };
        checked.map_err(|_| InvalidSignature)
    }
}

/// Puts a sum at the beginning of the room there is, and says how long it is.
fn write(room: &mut [u8; 64], sum: &[u8]) -> usize {
    room[..sum.len()].copy_from_slice(sum);
    sum.len()
}
