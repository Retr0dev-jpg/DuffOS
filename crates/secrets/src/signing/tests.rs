//! Tests of the file of a signing key.

use std::string::ToString;
use std::vec;
use std::vec::Vec;

use super::*;

/// The secret half that the file below keeps.
const SECRET: [u8; 32] = [7; 32];
const PASSPHRASE: &[u8] = b"correct horse battery";
const LITTLE: Strength = Strength { memory_kib: 64, rounds: 3 };

/// A file as another program makes it by the description: Argon2 and
/// ChaCha20-Poly1305 of OpenSSL, the public half as well, and HChaCha20 written
/// down from its draft.
const FILE: &str = "DuffOS signing key 1
public = ed25519 ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c
passphrase = argon2id m=64 t=3 404142434445464748494a4b4c4d4e4f505152535455565758595a5b5c5d5e5f
secret = xchacha20poly1305 606162636465666768696a6b6c6d6e6f7071727374757677 0530d3610b5db3be00a15d6700621d3b415cd6b353aed250a3794b6230d51132a079b1ec5aa893502072cf74dea22430
";

fn memory() -> Vec<Block> {
    vec![Block::new(); LITTLE.memory_kib as usize]
}

fn open(text: &str, passphrase: &[u8]) -> Result<[u8; 32], SigningError> {
    let file = SigningFile::read(text)?;
    file.open(passphrase, &mut memory()).map(|secret| *secret)
}

fn public() -> Key {
    *SigningFile::read(FILE).unwrap().public()
}

#[test]
fn a_file_is_what_another_program_makes_by_its_description() {
    let mut secret = SecretKey::empty();
    secret.copy_from_slice(&SECRET);
    let random = core::array::from_fn(|index| 0x40 + index as u8);
    let made = make(&secret, &public(), PASSPHRASE, &random, LITTLE, &mut memory()).unwrap();
    assert_eq!(made, FILE);
    assert!(!made.contains(&digits(&SECRET)));
    assert_eq!(open(FILE, PASSPHRASE), Ok(SECRET));
    assert_eq!(SigningFile::read(FILE).unwrap().memory_needed(), Some(64 * 1024));
    // The lines may end as an editor on another system ends them.
    assert_eq!(open(&FILE.replace('\n', "\r\n"), PASSPHRASE), Ok(SECRET));
    assert_eq!(STRENGTH.check(), Ok(STRENGTH));
}

#[test]
fn only_the_passphrase_opens_it() {
    for wrong in ["", "correct horse", "correct horse battery ", "Correct horse battery"] {
        assert_eq!(open(FILE, wrong.as_bytes()), Err(SigningError::WrongPassphrase), "{wrong:?}");
    }
    let too_little = &mut memory()[1..];
    let error = SigningFile::read(FILE).unwrap().open(PASSPHRASE, too_little).unwrap_err();
    assert_eq!(error, SigningError::Password(PasswordError::TooLittleMemory));
}

/// Whatever is changed, no other key comes out, and none is said to be another
/// one's.
#[test]
fn a_file_in_which_one_sign_is_another_gives_nothing() {
    for at in 0..FILE.len() {
        let mut changed = FILE.to_string().into_bytes();
        changed[at] = if changed[at] == b'1' { b'2' } else { b'1' };
        let changed = String::from_utf8(changed).unwrap();
        assert!(open(&changed, PASSPHRASE).is_err(), "sign {at}");
    }
    for length in 0..FILE.len() - 1 {
        assert!(open(&FILE[..length], PASSPHRASE).is_err(), "cut after {length} signs");
    }
}

#[test]
fn a_file_says_what_is_wrong_with_it() {
    let read = |text: &str| SigningFile::read(text).err();
    for wrong in ["", "DuffOS key 1\n", "-----BEGIN PRIVATE KEY-----\n", &FILE["DuffOS signing key 1\n".len()..]] {
        assert_eq!(read(wrong), Some(SigningError::NotAKey), "{wrong:?}");
    }
    let strong = FILE.replace("m=64", "m=4000000");
    for wrong in [
        &strong,
        &FILE.replace("t=3", "t=0"),
        &FILE.replace("m=64", "m=064"),
        &FILE.replace("t=3 ", ""),
        &FILE.replace("argon2id", "scrypt"),
        &FILE.replace("ed25519", "ed448"),
        &FILE.replace(" 40414243", " 404142"),
        &FILE.replace(" 40414243", " 4041424g"),
        &FILE.replace("xchacha20poly1305 ", ""),
        &format!("{FILE}secret = 00\n"),
        &format!("This key is public. It signs test packages only.\n{FILE}"),
    ] {
        assert_eq!(read(wrong), Some(SigningError::Damaged), "{wrong}");
    }
}

#[test]
fn a_secret_that_lies_open_has_to_say_so() {
    let open_file = format!("DuffOS signing key 1\npublic = {}\nsecret = {}\n", key_text(&public()), digits(&SECRET));
    assert_eq!(open(&open_file, b""), Err(SigningError::NotEncrypted));
    let for_everybody = format!("This key is public. It signs test packages only.\n{open_file}");
    assert_eq!(open(&for_everybody, b""), Ok(SECRET));
    assert_eq!(SigningFile::read(&for_everybody).unwrap().memory_needed(), None);
    // The one in the repository.
    let file = SigningFile::read(include_str!("../../../../tests/keys/test-maker.key")).unwrap();
    assert_eq!(file.memory_needed(), None);
    assert_eq!(key_text(file.public()), "ed25519 ca6a907de5d792922902cf1b19d45ef227caaacc713f999d5f25326ad39c22a0");
}
