//! What must not get through, whatever the other end sends. That everything
//! agrees with what others have made of the same standards is tried in
//! `tests/talk`.

use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use rustls::crypto::SupportedKxGroup;
use rustls::crypto::cipher::{InboundOpaqueMessage, Iv, OutboundPlainMessage};
use rustls::pki_types::SignatureVerificationAlgorithm;
use rustls::{ContentType, NamedGroup, ProtocolVersion, SupportedCipherSuite};

use super::*;

/// The same number every time, which is not zero.
struct Seven;

impl Random for Seven {
    fn fill(bytes: &mut [u8]) -> Result<(), NoRandom> {
        bytes.fill(7);
        Ok(())
    }
}

fn group(name: NamedGroup) -> &'static dyn SupportedKxGroup {
    *provider::<Seven>().kx_groups.iter().find(|group| group.name() == name).unwrap()
}

/// Only `rustls` can make a key of another length, so AES with 16 bytes is left
/// to `tests/talk`; it is the same code.
const KEY: [u8; 32] = [1; 32];

#[test]
fn a_record_that_is_too_short_is_refused() {
    for suite in ciphers::SUITES {
        for length in 0..64 {
            let mut bytes = vec![7; length];
            let message = InboundOpaqueMessage::new(ContentType::ApplicationData, ProtocolVersion::TLSv1_2, &mut bytes);
            let mut opener = match suite {
                SupportedCipherSuite::Tls13(suite) if suite.aead_alg.key_len() == KEY.len() => {
                    suite.aead_alg.decrypter(KEY.into(), Iv::copy(&[2; 12]))
                }
                SupportedCipherSuite::Tls12(suite) if suite.aead_alg.key_block_shape().enc_key_len == KEY.len() => {
                    let unseen = vec![2; suite.aead_alg.key_block_shape().fixed_iv_len];
                    suite.aead_alg.decrypter(KEY.into(), &unseen)
                }
                _ => continue,
            };
            assert!(opener.decrypt(message, 0).is_err(), "{:?}, {length}", suite.suite());
        }
    }
}

#[test]
fn half_a_key_that_gives_the_whole_away_is_refused() {
    // The points of the curve that have a small order, and what is the same
    // written otherwise (https://cr.yp.to/ecdh.html#validate).
    let small = [
        "0000000000000000000000000000000000000000000000000000000000000000",
        "0100000000000000000000000000000000000000000000000000000000000000",
        "e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800",
        "5f9c95bca3508c24b1d0b1559c83ef5b04445cc4581c8e86d8224eddd09f1157",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
    ];
    for half in small {
        let half: Vec<u8> = (0..32).map(|at| u8::from_str_radix(&half[at * 2..at * 2 + 2], 16).unwrap()).collect();
        assert!(group(NamedGroup::X25519).start().unwrap().complete(&half).is_err(), "{half:x?}");
    }
    let begun = group(NamedGroup::X25519).start().unwrap();
    for length in [0, 31, 33] {
        assert!(group(NamedGroup::X25519).start().unwrap().complete(&vec![9; length]).is_err());
    }
    let half = begun.pub_key().to_vec();
    assert!(begun.complete(&half).is_ok());
}

#[test]
fn half_a_key_that_is_no_point_of_the_curve_is_refused() {
    for name in [NamedGroup::secp256r1, NamedGroup::secp384r1] {
        let refused = |half: &[u8]| group(name).start().unwrap().complete(half).is_err();
        let begun = group(name).start().unwrap();
        let half = begun.pub_key().to_vec();
        let mut beside = half.clone();
        *beside.last_mut().unwrap() ^= 1;
        assert!(refused(&beside));
        // The point that is nowhere, one coordinate alone (which TLS does not
        // allow), and what is cut off or goes on.
        let short = [&[2 + (half[half.len() - 1] & 1)], &half[1..=half.len() / 2]].concat();
        assert!(refused(&[0]) && refused(&[]) && refused(&short));
        assert!(refused(&half[..half.len() - 1]) && refused(&[&half[..], &[0]].concat()));
        assert!(begun.complete(&half).is_ok());
    }
}

#[test]
fn a_good_signature_with_a_short_key_is_none() {
    let short = include_bytes!("../../../../tests/certificates/rsa1536.key.der");
    let long = include_bytes!("../../../../tests/certificates/rsa2048.key.der");
    for (key, is_good) in [(&short[..], false), (&long[..], true)] {
        let key = rsa::PrivateKey::from_pkcs8_der(key).unwrap();
        let public = rsa::pkcs1::EncodeRsaPublicKey::to_pkcs1_der(&key.to_public_key()).unwrap();
        assert_eq!(key.n().bit_width() as usize >= LEAST_RSA_BITS, is_good);
        let signed = rsa::pkcs1v15::SigningKey::<sha2::Sha256>::new(key).sign(b"a message").to_vec();
        let check = |message: &[u8]| {
            let algorithm: &dyn SignatureVerificationAlgorithm = provider::<Seven>().signature_verification_algorithms.mapping[5].1[0];
            algorithm.verify_signature(public.as_bytes(), message, &signed).is_ok()
        };
        assert_eq!(check(b"a message"), is_good);
        assert!(!check(b"a massage"));
    }
}

#[test]
fn keys_and_signatures_that_are_none_do_no_harm() {
    let rsa = rsa::PrivateKey::from_pkcs8_der(include_bytes!("../../../../tests/certificates/rsa2048.key.der")).unwrap();
    let rsa = rsa::pkcs1::EncodeRsaPublicKey::to_pkcs1_der(&rsa.to_public_key()).unwrap();
    let nist = [NamedGroup::secp256r1, NamedGroup::secp384r1].map(|name| group(name).start().unwrap().pub_key().to_vec());
    // Two numbers of ECDSA, one of them the smallest or the largest there is.
    let two = |first: &[u8], second: &[u8]| {
        let numbers = [&[2, first.len() as u8], first, &[2, second.len() as u8], second].concat();
        [&[0x30, numbers.len() as u8], &numbers[..]].concat()
    };
    let most = [&[0][..], &[0xFF; 48]].concat();
    let signatures =
        [vec![], vec![0; 256], vec![1; 256], vec![0xFF; 256], vec![0xFF; 1024], two(&[0], &[0]), two(&[1], &[1]), two(&most, &[1])];
    for algorithm in provider::<Seven>().signature_verification_algorithms.all {
        for key in [rsa.as_bytes(), &nist[0], &nist[1]] {
            // The key as it is, with every byte of it changed, and with an
            // end that is missing or that does not belong there.
            let changed = (0..key.len()).map(|at| {
                let mut other = key.to_vec();
                other[at] ^= 0x81;
                other
            });
            let others = [key.to_vec(), key[..key.len() - 1].to_vec(), [key, &[0]].concat(), vec![], vec![0]];
            for key in others.into_iter().chain(changed) {
                for signature in &signatures {
                    assert!(algorithm.verify_signature(&key, b"a message", signature).is_err());
                }
            }
        }
    }
}

#[test]
fn a_sealed_record_is_opened_again_and_no_other() {
    for suite in ciphers::SUITES {
        let Some(suite) = suite.tls13().filter(|suite| suite.aead_alg.key_len() == KEY.len()) else {
            continue;
        };
        let plain = OutboundPlainMessage {
            typ: ContentType::Handshake,
            version: ProtocolVersion::TLSv1_3,
            payload: b"hello"[..].into(),
        };
        let sealed = suite.aead_alg.encrypter(KEY.into(), Iv::copy(&[2; 12])).encrypt(plain, 5).unwrap().encode();
        let open = |bytes: &[u8], count| {
            let mut bytes = bytes[5..].to_vec();
            let message = InboundOpaqueMessage::new(ContentType::ApplicationData, ProtocolVersion::TLSv1_2, &mut bytes);
            let mut opener = suite.aead_alg.decrypter(KEY.into(), Iv::copy(&[2; 12]));
            opener.decrypt(message, count).map(|plain| (plain.typ, plain.payload.to_vec()))
        };
        assert_eq!(open(&sealed, 5), Ok((ContentType::Handshake, b"hello".to_vec())));
        assert!(open(&sealed, 6).is_err());
        for at in 5..sealed.len() {
            let mut other = sealed.clone();
            other[at] ^= 0x10;
            assert!(open(&other, 5).is_err(), "byte {at}");
        }
    }
}
