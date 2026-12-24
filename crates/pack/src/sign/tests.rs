//! Tests of the signatures and of signed packages.

use ed25519_dalek::{Signature as Ed25519, Signer, SigningKey, Verifier, VerifyingKey};

use super::*;
use crate::{Description, FORMAT, Head, SIGNED_FORMAT, build, from_memory, read_head};

/// Two makers of the tests, by their secret keys.
const ANNA: [u8; 32] = [7; 32];
const BRUNO: [u8; 32] = [8; 32];

/// Bytes from their digits.
fn hex(digits: &str) -> Vec<u8> {
    digits.as_bytes().chunks(2).map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
}

fn hex_text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A small package that is not signed.
fn clock() -> Vec<u8> {
    let description = Description {
        id: "clock".into(),
        name: "Clock".into(),
        version: "1.0.0".into(),
        program: "clock.app".into(),
        about: String::new(),
        needs: Vec::new(),
    };
    build(&description, &[("clock.app", b"the program"), ("docs/notes.txt", b"some notes\n")]).unwrap()
}

fn read(package: &[u8]) -> Result<Head, PackError> {
    read_head(package.len() as u64, from_memory(package))
}

/// Whether every signature of a package is right, and there is one.
fn is_signed(package: &[u8]) -> bool {
    let head = read(package).unwrap();
    !head.signatures.is_empty() && head.signatures.iter().all(|signature| verify(Kind::Package, &head.sum, signature))
}

/// The examples of RFC 8032, 7.1: secret key, key, message, signature.
#[test]
fn the_signatures_are_those_of_the_standard() {
    for [secret, key, message, signature] in [
        [
            "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
            "",
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        ],
        [
            "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
            "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
            "72",
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        ],
        [
            "c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7",
            "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
            "af82",
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
        ],
    ]
    .map(|example| example.map(hex))
    {
        let secret: [u8; 32] = secret.try_into().unwrap();
        assert_eq!(public_key(&secret).as_slice(), key);
        let signed = SigningKey::from_bytes(&secret).sign(&message);
        assert_eq!(signed.to_bytes().as_slice(), signature);
        assert!(VerifyingKey::from_bytes(&public_key(&secret)).unwrap().verify_strict(&message, &signed).is_ok());
    }
}

/// What the format says, made by others: the package and its signatures were put
/// together by a script from the description of the format, with the SHA-256 of
/// Python and the Ed25519 of OpenSSL.
#[test]
fn a_signed_package_is_what_its_description_says() {
    let plain = clock();
    assert_eq!(plain.len(), 241);
    assert_eq!(hex_text(&Sha256::of(&plain)), "4757a1d0c071ec4dcb8a944d48a737bd2c718b2cc7f1330f715a9703fc097a5e");
    assert_eq!(hex_text(&public_key(&ANNA)), "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c");
    let signed = sign_package(&sign_package(&plain, &ANNA).unwrap(), &BRUNO).unwrap();
    assert_eq!(signed.len(), 445);
    assert_eq!(hex_text(&Sha256::of(&signed)), "ed4dbcebbdf7c778d8cde04c02179dedfca6ee10ea89c6e02a4d72e1f9340153");
    let sum = read(&signed).unwrap().sum;
    for (kind, signature) in [
        (
            Kind::System,
            "61b1efd055730f4299ec9dd85ec23131c6ff2c4a210c5455e73beeb61a4f1c2613c396a34ada4fa2e5b2ae968438e3b1fbf64b22ab470c0d856d0764a66fec0d",
        ),
        (
            Kind::Catalogue,
            "ede871e0cdd89bdd38d19b8ba85aeb000a71362e3a45c6cc202351ce0ff99641a35050d11bf13204c5020a830a2529a17427c14aead59ccecece31794c586a0f",
        ),
    ] {
        assert_eq!(hex_text(&sign(&ANNA, kind, &sum).bytes), signature, "{kind:?}");
    }
    assert_eq!(fingerprint(&public_key(&ANNA)), "fe81 2c12 f3ab 4ce6");
}

#[test]
fn a_package_is_signed_without_a_change_to_the_rest() {
    let plain = clock();
    assert_eq!(plain[8..12], FORMAT.to_le_bytes());
    assert_eq!(read(&plain).unwrap().signatures, []);

    let once = sign_package(&plain, &ANNA).unwrap();
    assert_eq!(once[8..12], SIGNED_FORMAT.to_le_bytes());
    assert!(is_signed(&once));
    let (before, after) = (read(&plain).unwrap(), read(&once).unwrap());
    assert_eq!(after.description, before.description);
    assert_eq!(after.signatures.iter().map(|signature| signature.key).collect::<Vec<_>>(), [public_key(&ANNA)]);
    // Every file is where the head says, with the same bytes.
    for (old, new) in before.files.iter().zip(&after.files) {
        assert_eq!((&old.name, old.size, old.sum), (&new.name, new.size, new.sum));
        let bytes = |package: &[u8], offset: u64| package[offset as usize..][..old.size as usize].to_vec();
        assert_eq!(bytes(&plain, old.offset), bytes(&once, new.offset));
        crate::check_sum(new, from_memory(&once), &mut [0; 16]).unwrap();
    }

    // Another maker adds a signature, and the first one stays as it was.
    let twice = sign_package(&once, &BRUNO).unwrap();
    assert!(is_signed(&twice));
    let signatures = read(&twice).unwrap().signatures;
    assert_eq!(signatures[0], after.signatures[0]);
    assert_eq!(signatures[1].key, public_key(&BRUNO));
    assert_eq!(read(&twice).unwrap().sum, after.sum);
    // Whoever has signed already changes nothing.
    assert_eq!(sign_package(&twice, &ANNA).unwrap(), twice);
    // There is room for four.
    let full = sign_package(&sign_package(&twice, &[9; 32]).unwrap(), &[10; 32]).unwrap();
    assert!(is_signed(&full));
    assert_eq!(sign_package(&full, &[11; 32]), Err(PackError::Signatures("there are none, or more than there may be")));
}

#[test]
fn what_is_wrong_is_not_signed() {
    let mut damaged = clock();
    *damaged.last_mut().unwrap() ^= 1;
    assert!(matches!(sign_package(&damaged, &ANNA), Err(PackError::FileSum { .. })));
    assert!(matches!(sign_package(b"some words", &ANNA), Err(PackError::NotAPackage(_))));
    // Nobody puts a good signature beside a wrong one.
    let mut wrong = sign_package(&clock(), &ANNA).unwrap();
    let files = read(&wrong).unwrap().bytes as usize;
    let last = wrong.len() - files - 1;
    wrong[last] ^= 1;
    assert_eq!(sign_package(&wrong, &BRUNO), Err(PackError::Signatures("one of them is wrong")));
}

const KINDS: [Kind; 3] = [Kind::Package, Kind::System, Kind::Catalogue];

#[test]
fn a_signature_of_one_kind_is_none_of_another() {
    let sum = Sha256::of(b"a head");
    for made_for in KINDS {
        let signature = sign(&ANNA, made_for, &sum);
        for taken_for in KINDS {
            assert_eq!(verify(taken_for, &sum, &signature), taken_for == made_for, "{made_for:?} for {taken_for:?}");
        }
    }
    // The bare sum, without the words in front of it, is signed by nothing here.
    let bare = SigningKey::from_bytes(&ANNA).sign(&sum);
    for kind in KINDS {
        assert!(!verify(kind, &sum, &Signature { key: public_key(&ANNA), bytes: bare.to_bytes() }));
    }
}

#[test]
fn a_signature_with_one_bit_changed_is_wrong() {
    let sum = Sha256::of(b"a head");
    let good = sign(&ANNA, Kind::Package, &sum);
    assert!(verify(Kind::Package, &sum, &good));
    for bit in 0..8 * 32 {
        let (mut key, mut other) = (good, sum);
        key.key[bit / 8] ^= 1 << (bit % 8);
        assert!(!verify(Kind::Package, &sum, &key), "bit {bit} of the key");
        other[bit / 8] ^= 1 << (bit % 8);
        assert!(!verify(Kind::Package, &other, &good), "bit {bit} of the sum");
    }
    for bit in 0..8 * 64 {
        let mut changed = good;
        changed.bytes[bit / 8] ^= 1 << (bit % 8);
        assert!(!verify(Kind::Package, &sum, &changed), "bit {bit} of the signature");
    }
    // The second half is a number, and the same one with the order of the curve
    // added to it stands for the same: it is not taken for a second signature.
    let order = hex("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010");
    let (mut again, mut carry) = (good, 0);
    for (byte, more) in again.bytes[32..].iter_mut().zip(order) {
        let sum = u16::from(*byte) + u16::from(more) + carry;
        (*byte, carry) = (sum as u8, sum >> 8);
    }
    assert_eq!(carry, 0);
    assert!(!verify(Kind::Package, &sum, &again));
}

/// The keys with which something can be signed that is right for everything: the
/// points of small order, in every way they can be written.
#[test]
fn a_key_that_would_vouch_for_anything_is_none() {
    let mut keys: Vec<[u8; 32]> = Vec::new();
    for start in [
        // Order 1, 2, 4 and 8.
        "0100000000000000000000000000000000000000000000000000000000000000",
        "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "0000000000000000000000000000000000000000000000000000000000000000",
        "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
        "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
        // 0 and 1 once more, as the prime and one more than it.
        "edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
    ] {
        let mut key: [u8; 32] = hex(start).try_into().unwrap();
        keys.push(key);
        key[31] |= 0x80;
        keys.push(key);
    }
    let mut vouched = 0;
    for key in &keys {
        assert!(!is_key(key), "{}", hex_text(key));
        // The signature that needs no secret: the point 1 and the number 0.
        for point in &keys {
            let mut bytes = [0; 64];
            bytes[..32].copy_from_slice(point);
            for index in 0..16u8 {
                let sum = Sha256::of(&[index]);
                let signature = Signature { key: *key, bytes };
                assert!(!verify(Kind::Package, &sum, &signature), "{}", hex_text(key));
                // The other form of the check takes some of them, or this would
                // show nothing.
                vouched += usize::from(VerifyingKey::from_bytes(key).is_ok_and(|key| {
                    key.verify(&check::message(Kind::Package, &sum), &Ed25519::from_bytes(&bytes)).is_ok()
                }));
            }
        }
    }
    assert!(vouched > 100, "{vouched}");
    assert!(is_key(&public_key(&ANNA)));
}

#[test]
fn a_signed_package_that_was_cut_or_goes_on_is_not_read() {
    let signed = sign_package(&sign_package(&clock(), &ANNA).unwrap(), &BRUNO).unwrap();
    for length in 0..signed.len() {
        assert!(read(&signed[..length]).is_err(), "cut after {length} bytes");
    }
    let longer = [&signed[..], b"!"].concat();
    assert_eq!(read(&longer), Err(PackError::Length { said: signed.len() as u64, is: longer.len() as u64 }));
}

/// The block of `signed` with something done to it, and the rest as it is.
fn with_block(signed: &[u8], block: &[u8]) -> Vec<u8> {
    let head = read(signed).unwrap();
    let files = signed.len() - head.bytes as usize;
    let start = files - (BLOCK_HEAD_BYTES + head.signatures.len() * ENTRY_BYTES);
    [&signed[..start], block, &signed[files..]].concat()
}

#[test]
fn a_block_that_is_no_block_is_refused() {
    let signed = sign_package(&clock(), &ANNA).unwrap();
    let good = read(&signed).unwrap().signatures[0];
    assert_eq!(with_block(&signed, &block(&[good])), signed);
    let other = |byte: u8| Signature { key: [byte; 32], ..good };
    let none = "there are none, or more than there may be";
    for (wrong, why) in [
        (block(&[]), none),
        (block(&[good, other(1), other(2), other(3), other(4)]), none),
        ([BLOCK_START, &[0xff; 4][..], &good.key, &good.bytes].concat(), none),
        ([b"DUFFSIGM", &[1, 0, 0, 0][..], &good.key, &good.bytes].concat(), "they do not begin as signatures do"),
        (block(&[good, other(1), good]), "the same key has signed twice"),
    ] {
        assert_eq!(read(&with_block(&signed, &wrong)), Err(PackError::Signatures(why)));
        assert!(read_block(&wrong).is_err());
    }
    // One that says nothing of the block it has: its files are not where they would be.
    let mut silent = signed.clone();
    silent[8..12].copy_from_slice(&FORMAT.to_le_bytes());
    assert_eq!(read(&silent), Err(PackError::HeadSum));
    let mut later = signed;
    later[8..12].copy_from_slice(&3u32.to_le_bytes());
    let error = read(&later).unwrap_err();
    assert_eq!(error.to_string(), "it is a package in version 3 of the format, and this system reads version 2");
}

#[test]
fn a_block_can_be_a_file_of_its_own() {
    let sum = Sha256::of(b"DuffOS catalogue 1\n");
    let signatures = [sign(&ANNA, Kind::Catalogue, &sum), sign(&BRUNO, Kind::Catalogue, &sum)];
    let file = block(&signatures);
    assert_eq!(file.len(), 204);
    assert!(file.len() <= MAX_BLOCK_BYTES);
    assert_eq!(read_block(&file).unwrap(), signatures);
    for length in 0..file.len() {
        assert!(read_block(&file[..length]).is_err(), "cut after {length} bytes");
    }
    assert_eq!(read_block(&[&file[..], b"\n"].concat()), Err(PackError::Length { said: 204, is: 205 }));
}

#[test]
fn a_key_is_written_in_one_way() {
    let key = public_key(&ANNA);
    let text = key_text(&key);
    assert_eq!(text, "ed25519 ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c");
    assert_eq!(read_key(&text), Some(key));
    for wrong in [
        "",
        "ed25519",
        "ed25519 ",
        &text[8..],
        &text[..text.len() - 1],
        &text[..text.len() - 2],
        &format!("{text}00"),
        &format!("{text} "),
        &format!(" {text}"),
        &text.to_uppercase(),
        &text.replace("ea4a", "EA4A"),
        &text.replace("ed25519", "ed448"),
        &text.replace("ea4a", "e\u{e4}a"),
        &text.replace("ea4a", "+a4a"),
    ] {
        assert_eq!(read_key(wrong), None, "{wrong:?}");
    }
}

#[test]
fn a_maker_is_called_what_this_computer_knows() {
    let key = public_key(&ANNA);
    let known = |added| Maker::Known { name: "Anna's programs".into(), key, added };
    assert_eq!(Maker::Nobody.to_string(), "nobody");
    assert_eq!(known(false).to_string(), "Anna's programs");
    assert_eq!(known(true).to_string(), "Anna's programs (fe81 2c12 f3ab 4ce6)");
    assert_eq!(Maker::Unknown { key }.to_string(), "somebody unknown (fe81 2c12 f3ab 4ce6)");
}
