//! Tests: the outside crates against the examples of the standards, what is
//! made here against other programs, and everything that can be damaged.

use core::ops::Range;
use std::string::ToString;
use std::vec;
use std::vec::Vec;

use argon2::{Algorithm, Argon2, AssociatedData, ParamsBuilder, Version};
use chacha20poly1305::{AeadInOut, KeyInit, XChaCha20Poly1305, XNonce};
use duffos_pack::Sha256;

use crate::keyarea::{
    AREA_BYTES, COPIES, DATA_START, KeyArea, KeyAreaError, Kind, SLOT_RANDOM, SLOTS, Slot, UNIT_BYTES, VolumeKey, places,
};
use crate::password::{self, Block, DISK_STEPS, PasswordError, STEPS, Strength};
use crate::recovery::{self, BadKey};

fn bytes(hex: &str) -> Vec<u8> {
    let hex: Vec<u8> = hex.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect();
    hex.chunks(2).map(|pair| u8::from_str_radix(core::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
}

/// Bytes that count up from `first`.
fn from<const LENGTH: usize>(first: u8) -> [u8; LENGTH] {
    core::array::from_fn(|index| first.wrapping_add(index as u8))
}

/// A small deterministic generator, so that failures can be reproduced.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn bytes<const LENGTH: usize>(&mut self) -> [u8; LENGTH] {
        core::array::from_fn(|_| (self.next() >> 24) as u8)
    }
}

/// So little work that a test can do it a thousand times.
const LITTLE: Strength = Strength { memory_kib: 8, rounds: 1 };

fn memory(strength: Strength) -> Vec<Block> {
    vec![Block::new(); strength.memory_kib as usize]
}

// --- The outside crates and the standards ---------------------------------

#[test]
fn argon2id_gives_the_tag_of_the_standard() {
    // RFC 9106, section 5.3. It uses everything there is, also what the
    // passwords here do without.
    let params = ParamsBuilder::new()
        .m_cost(32)
        .t_cost(3)
        .p_cost(4)
        .data(AssociatedData::new(&[4; 12]).unwrap())
        .build()
        .unwrap();
    let mut tag = [0; 32];
    Argon2::new_with_secret(&[3; 8], Algorithm::Argon2id, Version::V0x13, params)
        .unwrap()
        .hash_password_into_with_memory(&[1; 32], &[2; 16], &mut tag, vec![Block::new(); 32])
        .unwrap();
    assert_eq!(tag[..], bytes("0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"));
}

#[test]
fn xchacha20_poly1305_gives_the_text_of_the_standard() {
    // draft-irtf-cfrg-xchacha-03, appendix A.3.1.
    let mut text = *b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, \
        sunscreen would be it.";
    let nonce = XNonce::from(from::<24>(0x40));
    let covered = bytes("50515253c0c1c2c3c4c5c6c7");
    let cipher = XChaCha20Poly1305::new(&from::<32>(0x80).into());
    let tag = cipher.encrypt_inout_detached(&nonce, &covered, text.as_mut_slice().into()).unwrap();
    assert_eq!(
        text[..],
        bytes(
            "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6
             708c54c216cb96b72e1213b4522f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff921f9664c97637da
             9768812f615c68b13b52e"
        )
    );
    assert_eq!(tag[..], bytes("c0875924c1c7987947deafd8780acf49"));
}

// --- Passwords ------------------------------------------------------------

/// Texts made by the reference implementation of Argon2, which is in C.
const TEXTS: [(&str, Strength, [u8; 16], &str); 4] = [
    (
        "secret",
        LITTLE,
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        "$argon2id$v=19$m=8,t=1,p=1$AAECAwQFBgcICQoLDA0ODw$qC3MajBlpjAwMv4m9YjIH86M+s1Xy5u81SSmdtU43Zs",
    ),
    (
        "",
        Strength { memory_kib: 64, rounds: 3 },
        [0xFF; 16],
        "$argon2id$v=19$m=64,t=3,p=1$/////////////////////w$fFWyWXdyFoxnzXOqhe8DOJnFyleR9fVXEBTf1slw1Qs",
    ),
    (
        "Città è già 日本",
        Strength { memory_kib: 1024, rounds: 1 },
        [240, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 254, 255],
        "$argon2id$v=19$m=1024,t=1,p=1$8PHy8/T19vf4+fr7/P3+/w$AhkJyArqre9HUQ5dK0n42oTtvc8QLrqdmJp2pLE3xmg",
    ),
    (
        "correct horse battery staple",
        STEPS[3],
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
        "$argon2id$v=19$m=7168,t=5,p=1$AAECAwQFBgcICQoLDA0ODw$8cZyfmGLYgTYc8avb2ZXWqFShr92bklhQdS/tplOl9k",
    ),
];

#[test]
fn a_password_gives_the_text_another_program_makes_of_it() {
    for (password, strength, salt, text) in TEXTS {
        let mut memory = memory(strength);
        assert_eq!(password::make(password.as_bytes(), salt, strength, &mut memory).unwrap(), text);
        assert_eq!(password::memory_needed(text), Ok(strength.memory_bytes()));
        assert_eq!(password::check(password.as_bytes(), text, &mut memory), Ok(true));
        // More memory than is needed changes nothing.
        memory.push(Block::new());
        assert_eq!(password::check(password.as_bytes(), text, &mut memory), Ok(true));
    }
    let key = password::derive(b"secret", &from(0), Strength { memory_kib: 64, rounds: 3 }, &mut [Block::new(); 64]);
    assert_eq!(key.unwrap()[..], bytes("43f21b59e5bf38dc01729fbd8633b44f6904b5584f1884b5224321ebb7b462b7"));
}

#[test]
fn only_the_right_password_is_right() {
    let mut memory = memory(LITTLE);
    let long = [b'x'; 128];
    let passwords: [&[u8]; 7] = [b"", b"a", b"A", b"a ", b"\0a", &long, &long[1..]];
    let texts = passwords.map(|password| password::make(password, [7; 16], LITTLE, &mut memory).unwrap());
    for (index, password) in passwords.iter().enumerate() {
        for (other, text) in texts.iter().enumerate() {
            assert_eq!(password::check(password, text, &mut memory), Ok(index == other), "{index} {other}");
        }
    }
    // With another salt it is another text for the same password.
    assert_ne!(password::make(b"a", [8; 16], LITTLE, &mut memory).unwrap(), texts[1]);
}

#[test]
fn a_damaged_text_never_lets_anybody_in() {
    let mut memory = memory(Strength { memory_kib: 99, rounds: 1 });
    let good = TEXTS[0].3;
    let mut check = |text: &str| {
        let _ = password::memory_needed(text);
        assert_ne!(password::check(b"secret", text, &mut memory), Ok(true), "{text}");
        password::check(b"secret", text, &mut memory)
    };
    for end in 0..good.len() {
        assert_eq!(check(&good[..end]), Err(PasswordError::Unreadable), "{end} signs");
        assert_eq!(check(&good[good.len() - end..]), Err(PasswordError::Unreadable), "the last {end} signs");
        let _ = check(&[&good[..end], &good[end + 1..]].concat());
        for sign in ["$", ",", "=", "0", "1", "9", "A", "a", "+", "/", "-", " ", "\n", "\0", "è"] {
            let _ = check(&[&good[..end], sign, &good[end..]].concat());
            if &good[end..end + 1] != sign {
                let _ = check(&[&good[..end], sign, &good[end + 1..]].concat());
            }
        }
    }
    // Another spelling of the same thing is no text that was made here.
    for (this, that) in [("m=8", "m=08"), ("m=8", "m=+8"), ("t=1", "t=01"), ("Dw$", "Dx$"), ("Dw$", "Dw==$"), ("id$v=19", "id")] {
        let text = good.replace(this, that);
        assert_ne!(text, good);
        assert_eq!(check(&text), Err(PasswordError::Unreadable), "{text}");
    }
}

#[test]
fn a_text_cannot_ask_for_everything() {
    let with = |memory: u64, rounds: u64, lanes: u64| {
        TEXTS[0].3.replace("m=8,t=1,p=1", &format!("m={memory},t={rounds},p={lanes}"))
    };
    const MIB: usize = 1024 * 1024;
    assert_eq!(password::memory_needed(&with(256 * 1024, 64, 1)), Ok(256 * MIB));
    for (memory, rounds) in [(256 * 1024 + 1, 1), (u32::MAX as u64, 1), (7, 1), (1, 1), (8, 65), (8, u32::MAX as u64)] {
        let text = with(memory, rounds, 1);
        assert_eq!(password::memory_needed(&text), Err(PasswordError::Strength), "{text}");
        assert_eq!(password::check(b"secret", &text, &mut [Block::new(); 8]), Err(PasswordError::Strength), "{text}");
    }
    for (memory, rounds, lanes) in [(1 << 32, 1, 1), (8, 1 << 32, 1), (0, 1, 1), (8, 0, 1), (64, 1, 2), (64, 1, 0)] {
        let text = with(memory, rounds, lanes);
        assert_eq!(password::memory_needed(&text), Err(PasswordError::Unreadable), "{text}");
    }
    // Nor can whoever makes one.
    let huge = Strength { memory_kib: u32::MAX, rounds: 1 };
    let nothing = Strength { memory_kib: 0, rounds: 0 };
    for strength in [huge, nothing] {
        assert_eq!(password::make(b"a", [0; 16], strength, &mut []), Err(PasswordError::Strength));
        assert_eq!(password::derive(b"a", &[0; 32], strength, &mut []).unwrap_err(), PasswordError::Strength);
    }
}

#[test]
fn too_little_memory_is_an_error_and_no_wrong_password() {
    let mut memory = [Block::new(); 7];
    assert_eq!(password::check(b"secret", TEXTS[0].3, &mut memory), Err(PasswordError::TooLittleMemory));
    assert_eq!(password::make(b"secret", [0; 16], LITTLE, &mut memory), Err(PasswordError::TooLittleMemory));
    assert_eq!(password::derive(b"secret", &[0; 32], LITTLE, &mut memory).unwrap_err(), PasswordError::TooLittleMemory);
}

#[test]
fn the_memory_is_wiped_whatever_the_answer_is() {
    let is_empty = |memory: &[Block]| memory.iter().all(|block| block.as_ref().iter().all(|word| *word == 0));
    let mut memory = memory(LITTLE);
    for password in [&b"secret"[..], b"wrong"] {
        password::check(password, TEXTS[0].3, &mut memory).unwrap();
        assert!(is_empty(&memory));
    }
    password::make(b"secret", [0; 16], LITTLE, &mut memory).unwrap();
    assert!(is_empty(&memory));
    password::derive(b"secret", &[0; 32], LITTLE, &mut memory).unwrap();
    assert!(is_empty(&memory));
}

#[test]
fn a_password_takes_an_eighth_of_the_memory_at_most() {
    const MIB: u64 = 1024 * 1024;
    for (ram, step) in [(0, 3), (50, 3), (76, 2), (95, 2), (96, 1), (151, 1), (152, 0), (512, 0), (1 << 20, 0)] {
        assert_eq!(password::strength_for(ram * MIB), STEPS[step], "{ram} MiB");
    }
    assert_eq!(password::strength_for(u64::MAX), STEPS[0]);
    assert_eq!(STEPS.map(Strength::memory_bytes), [19, 12, 9, 7].map(|mib| mib * MIB as usize));
}

#[test]
fn the_password_of_a_disk_is_more_work_where_there_is_the_memory() {
    const MIB: u64 = 1024 * 1024;
    let [(_, large), (_, small)] = DISK_STEPS;
    // What the firmware keeps for itself is no reason for less: up to an eighth of it.
    for (ram, strength) in [(1 << 20, large), (2048, large), (1792, large), (1791, small), (1024, small), (896, small)] {
        assert_eq!(password::strength_for_disk(ram * MIB), strength, "{ram} MiB");
    }
    for ram in [0, 64, 128, 512, 895] {
        assert_eq!(password::strength_for_disk(ram * MIB), password::strength_for(ram * MIB), "{ram} MiB");
    }
    assert_eq!(password::strength_for_disk(u64::MAX), large);
    // Each is more work than every one that is less, and all of them can be opened again.
    assert!(large.work() > small.work() && STEPS.iter().all(|step| small.work() > step.work()));
    let mut memory = memory(large);
    for strength in [large, small] {
        assert!(password::derive(b"a", &[0; 32], strength, &mut memory).is_ok());
    }
}

// --- The key area ---------------------------------------------------------

/// The partition ends with a sector that is no part of whole 4096 bytes.
const PARTITION: u64 = 301 * 1024 * 1024 + AREA_BYTES as u64 + 512;
const DATA: Range<u64> = DATA_START..301 * 1024 * 1024;

fn read(copy_1: &[u8], copy_2: &[u8]) -> Result<KeyArea, KeyAreaError> {
    KeyArea::read(PARTITION, copy_1, copy_2)
}

fn volume_key() -> VolumeKey {
    let mut key = VolumeKey::empty();
    *key = core::array::from_fn(|index| (index * 7 + 3) as u8);
    key
}

const ANNA: Slot<'_> = Slot { kind: Kind::Password, user: 1, name: "Anna" };
const RECOVERY: Slot<'_> = Slot { kind: Kind::RecoveryKey, user: 0, name: "" };

/// An area with Anna's password and a recovery key.
fn area() -> KeyArea {
    let mut memory = [Block::new(); 64];
    let mut area = KeyArea::new(from(0x10), PARTITION).unwrap();
    area.set_label("Disk of Anna — è");
    area.set_layout(7);
    area.set_language(2);
    let random = |salt, nonce| -> [u8; SLOT_RANDOM] { [&from::<32>(salt)[..], &from::<24>(nonce)].concat().try_into().unwrap() };
    let strength = Strength { memory_kib: 64, rounds: 2 };
    assert_eq!(area.add(ANNA, b"secret", &volume_key(), &random(0, 100), strength, &mut memory), Ok(0));
    let strength = Strength { memory_kib: 32, rounds: 1 };
    assert_eq!(area.add(RECOVERY, &from::<24>(1), &volume_key(), &random(50, 200), strength, &mut memory), Ok(1));
    area
}

/// Adds a slot that is no work to open.
fn add(area: &mut KeyArea, slot: Slot<'_>, secret: &[u8]) -> Result<usize, KeyAreaError> {
    let random = core::array::from_fn(|index| secret.get(index).map_or(0x5A, |byte| byte ^ 0xA5));
    area.add(slot, secret, &volume_key(), &random, LITTLE, &mut [Block::new(); 8])
}

/// Memory for a password, in which nothing of it may be left.
struct Wiped(Vec<Block>);

impl Wiped {
    fn of(bytes: usize) -> Option<Self> {
        Some(Self(vec![Block::new(); bytes / size_of::<Block>()]))
    }
}

impl AsMut<[Block]> for Wiped {
    fn as_mut(&mut self) -> &mut [Block] {
        &mut self.0
    }
}

impl Drop for Wiped {
    fn drop(&mut self) {
        assert!(self.0.iter().all(|block| block.as_ref().iter().all(|word| *word == 0)));
    }
}

fn open(area: &KeyArea, secret: &[u8], kind: Kind) -> Result<usize, KeyAreaError> {
    let (slot, key) = area.open(secret, kind, Wiped::of)?;
    assert!(key[..] == volume_key()[..]);
    Ok(slot)
}

/// Writes the area to a disk that takes everything, and gives what went to both
/// places.
fn written(area: &mut KeyArea) -> [u8; AREA_BYTES] {
    let mut copies = Vec::new();
    let written = area.write(|_, copy| {
        copies.push(*copy);
        Ok::<(), ()>(())
    });
    assert_eq!(written, Ok(()));
    assert!(!area.has_to_be_written());
    assert_eq!(copies.len(), COPIES);
    assert!(copies[0] == copies[1]);
    copies[0]
}

/// Puts the sum right again after a change, as somebody would who means harm.
fn with_sum(mut copy: [u8; AREA_BYTES]) -> [u8; AREA_BYTES] {
    let sum = Sha256::of(&copy[..2176]);
    copy[2176..2208].copy_from_slice(&sum);
    copy
}

#[test]
fn the_area_is_what_another_program_makes_by_its_description() {
    // The whole area as a script in another language makes it from the
    // description of the format. It has Argon2id and HChaCha20 of its own, and
    // the rest from OpenSSL.
    let copy = written(&mut area());
    assert_eq!(Sha256::of(&copy)[..], bytes("98c2add4f9be28575db744dd3b28118551a0f22b4611b70d2db339d5af878dd6"));
    assert_eq!(copy[128..144], bytes("01010000400000000200000001000000"));
    // The key is nowhere in it.
    let key = volume_key();
    assert!(!copy.windows(16).any(|window| key.windows(16).any(|part| part == window)));
}

#[test]
fn what_is_written_is_read_again() {
    let mut area = area();
    let copy = written(&mut area);
    let read = read(&copy, &copy).unwrap();
    assert!(!read.has_to_be_written());
    assert_eq!(read.data(), DATA);
    assert_eq!((read.label(), read.layout(), read.language()), ("Disk of Anna — è", 7, 2));
    assert_eq!(read.slots().collect::<Vec<_>>(), [(0, ANNA), (1, RECOVERY)]);
    assert_eq!(read.memory_needed(Kind::Password), 64 * 1024);
    assert_eq!(read.memory_needed(Kind::RecoveryKey), 32 * 1024);
    assert_eq!(open(&read, b"secret", Kind::Password), Ok(0));
    assert_eq!(open(&read, &from::<24>(1), Kind::RecoveryKey), Ok(1));
}

#[test]
fn each_slot_opens_with_its_own_secret_and_no_other() {
    let mut area = KeyArea::new([9; 16], PARTITION).unwrap();
    assert_eq!(area.memory_needed(Kind::Password), 0);
    assert_eq!(open(&area, b"", Kind::Password), Err(KeyAreaError::WrongSecret));
    let secrets = ["one", "two", "", "four", "five", "six", "seven", "eight"];
    for (number, secret) in secrets.iter().enumerate() {
        let kind = if number % 3 == 2 { Kind::RecoveryKey } else { Kind::Password };
        assert_eq!(add(&mut area, Slot { kind, user: number as u8, name: secret }, secret.as_bytes()), Ok(number));
    }
    assert_eq!(add(&mut area, ANNA, b"nine"), Err(KeyAreaError::Full));
    let copy = written(&mut area);
    let area = read(&copy, &copy).unwrap();
    for (number, secret) in secrets.iter().enumerate() {
        let (kind, other) = match number % 3 {
            2 => (Kind::RecoveryKey, Kind::Password),
            _ => (Kind::Password, Kind::RecoveryKey),
        };
        assert_eq!(open(&area, secret.as_bytes(), kind), Ok(number));
        // A password is no recovery key.
        assert_eq!(open(&area, secret.as_bytes(), other), Err(KeyAreaError::WrongSecret));
    }
    assert_eq!(open(&area, b"nine", Kind::Password), Err(KeyAreaError::WrongSecret));
}

#[test]
fn a_slot_there_is_no_memory_for_keeps_nobody_from_the_others() {
    // The first slot asks for more than the others, as if it was made in a larger computer.
    let mut area = KeyArea::new([9; 16], PARTITION).unwrap();
    let much = Strength { memory_kib: 64, rounds: 3 };
    let middle = Strength { memory_kib: 32, rounds: 1 };
    let random = [0x5A; SLOT_RANDOM];
    for (secret, kind, strength) in [
        (&b"large"[..], Kind::Password, much),
        (b"middle", Kind::Password, middle),
        (b"small", Kind::Password, LITTLE),
        (b"key", Kind::RecoveryKey, LITTLE),
    ] {
        area.add(Slot { kind, user: 0, name: "" }, secret, &volume_key(), &random, strength, &mut memory(strength)).unwrap();
    }
    let with = |secret: &[u8], kind, most_kib: usize| {
        let mut asked = Vec::new();
        let opened = area.open(secret, kind, |bytes| {
            asked.push(bytes / 1024);
            if bytes / 1024 > most_kib { None } else { Wiped::of(bytes) }
        });
        (opened.map(|(slot, _)| slot), asked)
    };
    // The cheap ones first, and no more than are needed.
    assert_eq!(with(b"small", Kind::Password, 64), (Ok(2), vec![8]));
    assert_eq!(with(b"middle", Kind::Password, 64), (Ok(1), vec![8, 32]));
    assert_eq!(with(b"large", Kind::Password, 64), (Ok(0), vec![8, 32, 64]));
    assert_eq!(with(b"wrong", Kind::Password, 64), (Err(KeyAreaError::WrongSecret), vec![8, 32, 64]));
    // One there is no memory for is passed over. Whether this was its password nobody knows, and
    // that is no wrong one.
    let nobody_knows = KeyAreaError::Password(PasswordError::TooLittleMemory);
    assert_eq!(with(b"small", Kind::Password, 8), (Ok(2), vec![8]));
    assert_eq!(with(b"middle", Kind::Password, 32), (Ok(1), vec![8, 32]));
    assert_eq!(with(b"large", Kind::Password, 32), (Err(nobody_knows), vec![8, 32, 64]));
    assert_eq!(with(b"wrong", Kind::Password, 32), (Err(nobody_knows), vec![8, 32, 64]));
    // The recovery key asks for the least there is.
    assert_eq!(with(b"key", Kind::RecoveryKey, 8), (Ok(3), vec![8]));
    assert_eq!(with(b"wrong", Kind::RecoveryKey, 8), (Err(KeyAreaError::WrongSecret), vec![8]));
}

#[test]
fn a_password_that_is_taken_away_opens_nothing_and_the_last_one_stays() {
    let mut area = area();
    let old = written(&mut area);
    assert_eq!(add(&mut area, ANNA, b"new"), Ok(2));
    assert_eq!(area.remove(0), Ok(()));
    assert_eq!(open(&area, b"secret", Kind::Password), Err(KeyAreaError::WrongSecret));
    assert_eq!(open(&area, b"new", Kind::Password), Ok(2));
    // Nothing of the old slot is left.
    let new = written(&mut area);
    assert!(new[128..384].iter().all(|byte| *byte == 0));
    assert_eq!([0, 3, SLOTS, usize::MAX].map(|number| area.remove(number)), [Err(KeyAreaError::NoSuchSlot); 4]);
    assert_eq!(area.remove(1), Ok(()));
    assert_eq!(area.remove(2), Err(KeyAreaError::LastSlot));
    assert_eq!(open(&area, b"new", Kind::Password), Ok(2));
    // The place is free for the next one.
    assert_eq!(add(&mut area, RECOVERY, b"another"), Ok(0));
    assert_eq!(area.remove(2), Ok(()));
    assert_eq!(area.remove(0), Err(KeyAreaError::LastSlot));

    // The power goes between the two copies: the newer one counts, wherever
    // it is, and it is known that the old password is still in the other.
    for (copy_1, copy_2) in [(old, new), (new, old)] {
        let area = read(&copy_1, &copy_2).unwrap();
        assert!(area.has_to_be_written());
        assert_eq!(open(&area, b"secret", Kind::Password), Err(KeyAreaError::WrongSecret));
        assert_eq!(open(&area, b"new", Kind::Password), Ok(2));
    }
}

#[test]
fn the_only_good_copy_is_written_last() {
    /// The places in the order they are written in, if the disk takes so many.
    fn order(area: &mut KeyArea, takes: usize) -> Vec<u64> {
        let mut places = Vec::new();
        let done = area.write(|place, _| {
            places.push(place);
            if places.len() > takes { Err(()) } else { Ok(()) }
        });
        assert_eq!(done.is_ok(), takes >= 2);
        assert_eq!(area.has_to_be_written(), takes < 2);
        places
    }
    let [first, second] = places(PARTITION).unwrap();
    let mut area = area();
    let old = written(&mut area);
    let new = written(&mut area);
    let bad = [0; AREA_BYTES];
    for (copy_1, copy_2, expected) in [
        (&new, &new, [second, first]),
        (&new, &old, [second, first]),
        (&new, &bad, [second, first]),
        (&old, &new, [first, second]),
        (&bad, &new, [first, second]),
    ] {
        let read = || read(copy_1, copy_2).unwrap();
        let mut area = read();
        assert_eq!(order(&mut area, 2), expected);
        // Both are good now, and remain so in either order.
        assert_eq!(order(&mut area, 2), expected);
        // The disk refuses the first one: the good one is not touched, now or
        // when it is tried again.
        let mut area = read();
        assert_eq!(order(&mut area, 0), expected[..1]);
        assert_eq!(order(&mut area, 2), expected);
        // It refuses the second one, which is damaged by that. The one that was
        // written before is the good one now.
        let mut area = read();
        assert_eq!(order(&mut area, 1), expected);
        assert_eq!(order(&mut area, 2), [expected[1], expected[0]]);
    }
    assert_eq!(order(&mut KeyArea::new([0; 16], PARTITION).unwrap(), 2), [second, first]);
}

#[test]
fn the_disk_can_be_opened_however_often_the_power_goes() {
    // A disk that has the two copies and nothing else. When the power goes, any
    // of the eight sectors of the copy that is being written have arrived.
    const SECTOR: usize = 512;
    let mut dice = Rng(0xC07);
    let mut disk = [written(&mut area()); 2];
    let mut cuts = [0; 2];
    for round in 1..=5000 {
        let mut area = read(&disk[0], &disk[1]).unwrap();
        // What a cut has left is put in order first, and that is cut as often.
        if !area.has_to_be_written() {
            area.set_label(&round.to_string());
        }
        // While the first copy is written, the second, or not at all.
        let cut = dice.below(3);
        let mut done = 0;
        let _ = area.write(|place, copy| {
            let old = &mut disk[places(PARTITION).unwrap().iter().position(|copy| *copy == place).unwrap()];
            if done == cut {
                cuts[done] += 1;
                for (old, new) in old.chunks_mut(SECTOR).zip(copy.chunks(SECTOR)) {
                    if dice.below(2) == 0 {
                        old.copy_from_slice(new);
                    }
                }
                return Err(());
            }
            *old = *copy;
            done += 1;
            Ok(())
        });
        let left = read(&disk[0], &disk[1]).unwrap_or_else(|error| panic!("round {round}: {error}"));
        assert_eq!(left.slots().collect::<Vec<_>>(), [(0, ANNA), (1, RECOVERY)]);
        if done > 0 {
            // One copy with the change is there, so the change holds.
            assert_eq!(left.label(), area.label(), "round {round}");
        }
    }
    assert!(cuts.iter().all(|cuts| *cuts > 1000), "{cuts:?}");
    let area = read(&disk[0], &disk[1]).unwrap();
    assert_eq!(open(&area, b"secret", Kind::Password), Ok(0));
}

#[test]
fn the_generations_go_round() {
    let mut last = written(&mut area());
    last[12..16].fill(0xFF);
    let last = with_sum(last);
    let mut area = read(&last, &last).unwrap();
    area.set_label("later");
    let next = written(&mut area);
    assert_eq!(next[12..16], [0; 4]);
    for (copy_1, copy_2) in [(last, next), (next, last)] {
        assert_eq!(read(&copy_1, &copy_2).unwrap().label(), "later");
    }
}

#[test]
fn every_wrong_bit_is_noticed_and_the_other_copy_takes_over() {
    let mut area = area();
    let good = written(&mut area);
    area.set_label("newer");
    let newer = written(&mut area);
    for bit in 0..2208 * 8 {
        let mut damaged = newer;
        damaged[bit / 8] ^= 1 << (bit % 8);
        let expected = if bit < 64 { KeyAreaError::NoKeyArea } else { KeyAreaError::Damaged };
        assert_eq!(read(&damaged, &[]).unwrap_err(), expected, "bit {bit}");
        assert_eq!(read(&[], &damaged).unwrap_err(), expected, "bit {bit}");
        if bit % 97 == 0 {
            for (copy_1, copy_2) in [(&damaged, &good), (&good, &damaged)] {
                let area = read(copy_1, copy_2).unwrap();
                assert!(area.has_to_be_written());
                assert_eq!(area.label(), "Disk of Anna — è");
            }
        }
    }
    // What follows the sum says nothing. NTFS has a copy of its boot sector in the last sector
    // of a partition: a whole one at the end is still one after a disk was formatted that way.
    let mut rest = good;
    rest[2208..].fill(0xEE);
    assert!(!read(&rest, &good).unwrap().has_to_be_written());
}

#[test]
fn a_piece_of_an_area_is_none() {
    let good = written(&mut area());
    for length in 0..2208 {
        let expected = if length < 8 { KeyAreaError::NoKeyArea } else { KeyAreaError::Damaged };
        assert_eq!(read(&good[..length], &[0; AREA_BYTES]).unwrap_err(), expected, "{length} bytes");
        assert!(read(&good[..length], &good).is_ok());
    }
    assert!(read(&good[..2208], &[]).is_ok());
    assert_eq!(read(&[0; AREA_BYTES], &[0xFF; AREA_BYTES]).unwrap_err(), KeyAreaError::NoKeyArea);
}

#[test]
fn what_this_version_does_not_know_is_not_opened_by_it() {
    let good = written(&mut area());
    // The version, the cipher, the size of a piece.
    for (at, value) in [(8, 0u32), (8, 2), (32, 0), (32, 2), (36, 512), (36, 0), (36, 8192)] {
        let mut other = good;
        other[at..at + 4].copy_from_slice(&value.to_le_bytes());
        let other = with_sum(other);
        assert_eq!(read(&other, &[]).unwrap_err(), KeyAreaError::Unknown, "{value} at {at}");
        assert_eq!(read(&[], &other).unwrap_err(), KeyAreaError::Unknown);
        // The other copy is out of date: a later version was cut off between the two. Nobody
        // opens the disk with it, and nobody writes it over the later one.
        assert_eq!(read(&other, &good).unwrap_err(), KeyAreaError::Unknown);
        assert_eq!(read(&good, &other).unwrap_err(), KeyAreaError::Unknown);
        // One that is damaged and only looks as if it was from later is a damaged one.
        let mut damaged = other;
        damaged[100] ^= 1;
        assert!(read(&damaged, &good).unwrap().has_to_be_written());
    }
    // A slot of a kind from later is left as it is, and is not in the way.
    let mut later = good;
    later[128 + 2 * 256] = 3;
    let mut area = read(&with_sum(later), &[]).unwrap();
    assert_eq!(area.slots().count(), 2);
    assert_eq!(add(&mut area, ANNA, b"next"), Ok(3));
    assert_eq!(written(&mut area)[128 + 2 * 256], 3);
    // It opens nothing here, so it does not count as the last one.
    assert_eq!([area.remove(0), area.remove(1)], [Ok(()); 2]);
    assert_eq!(area.remove(3), Err(KeyAreaError::LastSlot));
    assert_eq!(area.remove(2), Ok(()));
}

#[test]
fn the_data_are_between_the_copies_and_in_whole_pieces() {
    let piece = u64::from(UNIT_BYTES);
    let last = |partition| places(partition).map(|[first, second]| (first, second));
    assert_eq!(last(PARTITION), Some((0, DATA.end)));
    // What is no whole piece at the end of the partition is left alone.
    for more in [0, 512, piece - 512] {
        assert_eq!(last(DATA_START + 2 * piece + more), Some((0, DATA_START + piece)));
        let area = KeyArea::new([0; 16], DATA_START + 2 * piece + more).unwrap();
        assert_eq!((area.data(), area.places()), (DATA_START..DATA_START + piece, [0, DATA_START + piece]));
    }
    for small in [0, 512, piece, DATA_START, DATA_START + 2 * piece - 1] {
        assert_eq!(last(small), None, "{small}");
        assert_eq!(KeyArea::new([0; 16], small).unwrap_err(), KeyAreaError::Range, "{small}");
        assert_eq!(KeyArea::read(small, &[], &[]).unwrap_err(), KeyAreaError::NoKeyArea, "{small}");
    }
    let whole = u64::MAX / piece * piece - piece;
    assert_eq!(KeyArea::new([0; 16], u64::MAX).unwrap().data(), DATA_START..whole);

    // Nor does one that was read say that they are elsewhere: over the copy at the end, for one.
    let good = written(&mut area());
    let long = |value: u64| value.to_le_bytes();
    let with = |begin: u64, length: u64| {
        let mut other = good;
        other[40..48].copy_from_slice(&long(begin));
        other[48..56].copy_from_slice(&long(length));
        read(&with_sum(other), &[]).map(|area| area.data())
    };
    let all = DATA.end - DATA.start;
    assert_eq!(with(DATA_START, all), Ok(DATA));
    assert_eq!(with(2 * DATA_START, piece), Ok(2 * DATA_START..2 * DATA_START + piece));
    for (begin, length) in [
        (0, piece),
        (DATA_START - piece, piece),
        (DATA_START, 0),
        (DATA_START, u64::MAX),
        (DATA_START, all + piece),
        (u64::MAX / piece * piece, piece),
        (DATA_START, 100),
        (DATA_START + 512, piece),
    ] {
        assert_eq!(with(begin, length), Err(KeyAreaError::Damaged), "{length} at {begin}");
    }
    // A partition that was made smaller has no room for them any more, and one that was made
    // larger has the second copy at another place from the next change on.
    assert_eq!(KeyArea::read(PARTITION - piece, &good, &good).unwrap_err(), KeyAreaError::Damaged);
    let mut larger = KeyArea::read(PARTITION + 8 * piece, &good, &[]).unwrap();
    let mut written_to = Vec::new();
    larger.write(|place, _| {
        written_to.push(place);
        Ok::<(), ()>(())
    })
    .unwrap();
    assert_eq!((larger.data(), written_to), (DATA, vec![DATA.end + 8 * piece, 0]));
}

#[test]
fn a_slot_opens_only_where_it_was_made_and_as_it_was_made() {
    let good = written(&mut area());
    let opens = |copy: [u8; AREA_BYTES]| {
        let Ok(area) = read(&with_sum(copy), &[]) else {
            return false;
        };
        // With the memory it had, so that nobody asks for more.
        match area.open(b"secret", Kind::Password, |bytes| Wiped::of(bytes.min(64 * 1024))) {
            Ok((_, key)) => {
                assert!(key[..] == volume_key()[..]);
                true
            }
            Err(_) => false,
        }
    };
    assert!(opens(good));
    // Each byte of the slot changes something, but for the name and the zeros
    // behind it; and so does what says how and where the disk is encrypted.
    // What is in front of the slots besides changes without a password.
    for at in 8..384 {
        let mut other = good;
        other[at] ^= 0x10;
        assert_eq!(opens(other), (12..16).contains(&at) || (56..128).contains(&at) || at >= 128 + 152, "byte {at}");
    }
    // Data that begin a whole piece later, or end one earlier, are data that could be there.
    for begin in [DATA_START, DATA_START + 4096] {
        let mut other = good;
        other[40..48].copy_from_slice(&begin.to_le_bytes());
        other[48..56].copy_from_slice(&(DATA.end - DATA_START - 4096).to_le_bytes());
        assert!(read(&with_sum(other), &[]).is_ok() && !opens(other), "from {begin}");
    }
    // Another user, by which somebody would be signed in as him.
    let mut other = good;
    other[129] = 0;
    assert!(!opens(other));
    // The same slot in another place.
    let mut other = good;
    other.copy_within(128..384, 128 + 5 * 256);
    other[128..384].fill(0);
    assert!(!opens(other));
}

#[test]
fn a_slot_cannot_ask_for_everything_and_does_not_hide_the_others() {
    let mut area = area();
    add(&mut area, ANNA, b"third").unwrap();
    let good = written(&mut area);
    // Memory, rounds, lanes of the first slot.
    for (at, value) in [(132, u32::MAX), (132, 0), (136, u32::MAX), (136, 0), (140, 0), (140, 2)] {
        let mut other = good;
        other[at..at + 4].copy_from_slice(&value.to_le_bytes());
        let area = read(&with_sum(other), &[]).unwrap();
        assert_eq!(area.memory_needed(Kind::Password), LITTLE.memory_bytes());
        assert_eq!(open(&area, b"third", Kind::Password), Ok(2));
        assert_eq!(open(&area, b"secret", Kind::Password), Err(KeyAreaError::WrongSecret));
    }
}

#[test]
fn names_that_are_too_long_end_with_a_whole_letter() {
    let mut area = area();
    let long = "è".repeat(100);
    area.set_label(&long);
    assert_eq!(area.label(), "è".repeat(32));
    area.set_label(&["a", &long].concat());
    assert_eq!(area.label(), ["a", &"è".repeat(31)].concat());
    // Nor is half a letter on the disk.
    assert_eq!(written(&mut area)[126..128], [0xA8, 0]);
    area.set_label("short");
    assert_eq!(area.label(), "short");
    let full = "0123456789abcdef".repeat(4);
    let number = add(&mut area, Slot { name: &full, ..ANNA }, b"x").unwrap();
    assert_eq!(area.slots().find(|(slot, _)| *slot == number).unwrap().1.name, full);
    // One that is no text any more ends where it stops being one.
    let mut copy = written(&mut area);
    copy[64..70].copy_from_slice(b"ab\xFFcd\0");
    assert_eq!(read(&with_sum(copy), &[]).unwrap().label(), "ab");
}

#[test]
fn an_area_of_dice_gives_errors_and_no_panic() {
    let mut dice = Rng(0x9E37_79B9_7F4A_7C15);
    let good = written(&mut area());
    let mut readable = 0;
    for _ in 0..3000 {
        let mut copy = good;
        for _ in 0..1 + dice.below(40) {
            let at = dice.below(2176);
            copy[at] = [0, 0xFF, dice.next() as u8][dice.below(3)];
        }
        let Ok(mut area) = read(&with_sum(copy), &[]) else {
            continue;
        };
        readable += 1;
        let _ = (area.data(), area.label().len(), area.layout(), area.language(), area.slots().count());
        for kind in [Kind::Password, Kind::RecoveryKey] {
            assert!(area.memory_needed(kind) <= 256 * 1024 * 1024);
            let _ = area.open(b"secret", kind, |bytes| Wiped::of(bytes.min(64 * 1024)));
        }
        let _ = add(&mut area, ANNA, b"more");
        for number in 0..SLOTS {
            let _ = area.remove(number);
        }
        assert!(area.slots().count() >= 1);
        let copy = written(&mut area);
        assert!(read(&copy, &copy).is_ok());
    }
    assert!(readable > 1000, "only {readable} could be read");
}

#[test]
fn a_key_is_not_shown() {
    assert_eq!(format!("{:?}", volume_key()), "Secret(..)");
}

// --- The recovery key -----------------------------------------------------

#[test]
fn a_recovery_key_has_eight_groups_of_five() {
    assert_eq!(recovery::to_text(&[0; 24]).as_str(), "00000-00000-00000-00000-00000-00000-00000-00000");
    // The others as a script makes them that divides by the polynomial of the
    // sum, bit by bit.
    let text = recovery::to_text(&[0xFF; 24]);
    assert_eq!(text.as_str(), "ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ-ZZZZZ-ZZZTK");
    let text = recovery::to_text(&from(0));
    assert_eq!(text.len(), 47);
    assert_eq!(text.as_str(), "000G4-0R40M-30E20-9185G-R38E1-W8124-GK2GA-HC5XX");
}

#[test]
fn a_recovery_key_is_read_as_it_is_typed() {
    let mut dice = Rng(77);
    for _ in 0..500 {
        let key: [u8; 24] = dice.bytes();
        let text = recovery::to_text(&key);
        let spellings = [
            text.to_string(),
            text.to_lowercase(),
            text.replace('-', ""),
            text.replace('-', " "),
            format!("\t {}\r\n", text.replace('-', " - ")),
            text.replace('0', "O").replace('1', "I"),
            text.replace('0', "o").replace('1', "l"),
            text.replace('1', "i").to_lowercase(),
        ];
        for spelling in spellings {
            assert_eq!(recovery::from_text(&spelling).as_deref(), Ok(&key), "{spelling}");
        }
    }
}

#[test]
fn every_wrong_sign_and_every_swap_is_noticed() {
    let mut dice = Rng(5);
    for _ in 0..20 {
        let text = recovery::to_text(&dice.bytes()).replace('-', "").into_bytes();
        let read = |signs: &[u8]| recovery::from_text(core::str::from_utf8(signs).unwrap()).map(|key| *key);
        for at in 0..text.len() {
            for sign in *b"0123456789ABCDEFGHJKMNPQRSTVWXYZ" {
                let mut other = text.clone();
                other[at] = sign;
                assert_eq!(read(&other).is_err(), sign != text[at], "{} at {at}", sign as char);
            }
            if at > 0 && text[at] != text[at - 1] {
                let mut other = text.clone();
                other.swap(at, at - 1);
                assert_eq!(read(&other), Err(BadKey::Mistyped), "swapped at {at}");
            }
            let mut shorter = text.clone();
            shorter.remove(at);
            assert_eq!(read(&shorter), Err(BadKey::Length(39)));
            let mut longer = text.clone();
            longer.insert(at, b'7');
            assert_eq!(read(&longer), Err(BadKey::Length(41)));
        }
    }
}

#[test]
fn what_is_no_recovery_key_says_why() {
    let text = recovery::to_text(&from(1));
    let read = |text: &str| recovery::from_text(text).map(|key| *key);
    assert_eq!(read(""), Err(BadKey::Length(0)));
    assert_eq!(read(" - - "), Err(BadKey::Length(0)));
    assert_eq!(read(&text.repeat(1000)), Err(BadKey::Length(40_000)));
    for sign in ['U', 'u', '_', '.', '\0', 'è', 'К', '０', '\u{131}'] {
        assert_eq!(read(&text.replacen(text.chars().next().unwrap(), &sign.to_string(), 1)), Err(BadKey::Sign(sign)));
    }
    assert_eq!(BadKey::Sign('\n').to_string(), "a recovery key has no \"\\n\" in it");
}
