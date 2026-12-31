//! Tests of whose signatures count.

use super::*;
use crate::Sha256;
use crate::sign::{public_key, sign};

const ANNA: [u8; 32] = [7; 32];
const BRUNO: [u8; 32] = [8; 32];
const EVE: [u8; 32] = [9; 32];
/// The secret keys that a system of the tests comes with: the main one, and the
/// spare one of the same maker.
const MAIN: [u8; 32] = [1; 32];
const SPARE: [u8; 32] = [2; 32];

/// The keys of a system that has two of its own, and has been told to trust Anna.
fn keyring() -> Keyring {
    let all = &[Kind::Package, Kind::System, Kind::Catalogue];
    let trusted = |secret, name| Trusted { name, key: public_key(secret), kinds: all };
    let updates = Trusted { name: "Updates", key: public_key(&BRUNO), kinds: &[Kind::System] };
    let mut keys = Keyring::of([trusted(&MAIN, "The system"), trusted(&SPARE, "The system"), updates].iter());
    let anna = public_key(&ANNA);
    keys.add(&file_name(&anna), &file_text("Anna's programs", &anna)).unwrap();
    keys
}

fn sum() -> Sum {
    Sha256::of(b"a head")
}

/// What these have signed.
fn signed(kind: Kind, by: &[&[u8; 32]]) -> Vec<Signature> {
    by.iter().map(|secret| sign(secret, kind, &sum())).collect()
}

fn known(secret: &[u8; 32], name: &str, added: bool) -> Maker {
    Maker::Known { name: name.into(), key: public_key(secret), added }
}

fn unknown(secret: &[u8; 32]) -> Maker {
    Maker::Unknown { key: public_key(secret) }
}

/// The key that counts for all is the one that the owner of the project has made. Another
/// one in its place is one that somebody else has.
#[test]
fn an_ordinary_build_knows_the_maker_of_duffos_and_nobody_else() {
    let [main] = OF_DUFFOS else { panic!("the keys of DuffOS have changed: is that wanted?") };
    assert_eq!(key_text(&main.key), "ed25519 ba9a1492c9fc62e8ccb3b49aa78f0646d36f6282b68039f2a35381c374f916e3");
    assert_eq!(fingerprint(&main.key), "72ae d129 90d1 ad9f");
    for kind in [Kind::Package, Kind::System, Kind::Catalogue] {
        let holder = Keyring::of_the_system(false).holder(kind, &main.key);
        assert_eq!(holder, Maker::Known { name: "DuffOS".into(), key: main.key, added: false });
    }
    let test_maker = OF_TESTS[0].key;
    let ordinary = Keyring::of_the_system(false).holder(Kind::Package, &test_maker);
    assert_eq!(ordinary, Maker::Unknown { key: test_maker });
    for kind in [Kind::Package, Kind::System, Kind::Catalogue] {
        let holder = Keyring::of_the_system(true).holder(kind, &test_maker);
        assert_eq!(holder, Maker::Known { name: "Test maker".into(), key: test_maker, added: false });
    }
}

#[test]
fn the_key_of_the_tests_is_the_one_in_the_repository() {
    let file = include_str!("../../../../tests/keys/test-maker.key");
    let mut lines = file.lines();
    assert_eq!(lines.next(), Some("This key is public. It signs test packages only."));
    let secret = lines.find_map(|line| line.strip_prefix("secret = ")).unwrap();
    assert_eq!(public_key(&hex(secret)), OF_TESTS[0].key);
    assert!(file.contains(&key_text(&OF_TESTS[0].key)));
}

#[test]
fn a_maker_is_who_has_signed() {
    let keys = keyring();
    let maker = |by: &[&[u8; 32]]| keys.maker(Kind::Package, &sum(), &signed(Kind::Package, by)).unwrap();
    assert_eq!(maker(&[]), Maker::Nobody);
    assert_eq!(maker(&[&MAIN]), known(&MAIN, "The system", false));
    assert_eq!(maker(&[&ANNA]), known(&ANNA, "Anna's programs", true));
    assert_eq!(maker(&[&EVE]), unknown(&EVE));
    // Of several it is the first one with a name, wherever it stands.
    assert_eq!(maker(&[&EVE, &ANNA]), known(&ANNA, "Anna's programs", true));
    assert_eq!(maker(&[&ANNA, &EVE, &MAIN]), known(&ANNA, "Anna's programs", true));
    assert_eq!(maker(&[&EVE, &[10; 32]]), unknown(&EVE));
}

#[test]
fn a_key_counts_for_what_it_is_for() {
    let keys = keyring();
    let maker = |kind, by| keys.maker(kind, &sum(), &signed(kind, &[by]));
    // One that a user has added is for packages, and one of the system for what
    // stands beside it.
    assert_eq!(maker(Kind::Package, &ANNA), Ok(known(&ANNA, "Anna's programs", true)));
    assert_eq!(maker(Kind::System, &ANNA), Ok(unknown(&ANNA)));
    assert_eq!(maker(Kind::Catalogue, &ANNA), Ok(unknown(&ANNA)));
    assert_eq!(maker(Kind::System, &BRUNO), Ok(known(&BRUNO, "Updates", false)));
    assert_eq!(maker(Kind::Package, &BRUNO), Ok(unknown(&BRUNO)));
    // A signature for something else is a wrong one, whoever has made it.
    for (made_for, taken_for) in [(Kind::Package, Kind::System), (Kind::System, Kind::Package), (Kind::Catalogue, Kind::Package)] {
        assert_eq!(keys.maker(taken_for, &sum(), &signed(made_for, &[&MAIN])), Err(WrongSignature));
    }
}

#[test]
fn one_wrong_signature_is_one_too_many() {
    let keys = keyring();
    for wrong in 0..3 {
        let mut signatures = signed(Kind::Package, &[&MAIN, &ANNA, &EVE]);
        signatures[wrong].bytes[5] ^= 1;
        assert_eq!(keys.maker(Kind::Package, &sum(), &signatures), Err(WrongSignature), "the one with the number {wrong}");
    }
    // The signature of one under the key of the other.
    let mut signatures = signed(Kind::Package, &[&EVE]);
    signatures[0].key = public_key(&MAIN);
    assert_eq!(keys.maker(Kind::Package, &sum(), &signatures), Err(WrongSignature));
}

#[test]
fn the_same_maker_is_the_same_key_or_the_spare_one_of_the_system() {
    let keys = keyring();
    let same = |old: &[u8; 32], by: &[&[u8; 32]]| keys.same_maker(Kind::Package, &public_key(old), &signed(Kind::Package, by));
    assert_eq!(same(&MAIN, &[&MAIN]), Some(known(&MAIN, "The system", false)));
    assert_eq!(same(&MAIN, &[&SPARE]), Some(known(&SPARE, "The system", false)));
    assert_eq!(same(&EVE, &[&EVE]), Some(unknown(&EVE)));
    // Whoever adds a signature beside the right one does not take its place.
    assert_eq!(same(&EVE, &[&MAIN, &EVE]), Some(unknown(&EVE)));
    assert_eq!(same(&ANNA, &[&EVE, &ANNA]), Some(known(&ANNA, "Anna's programs", true)));
    for (old, by) in [(&MAIN, &[&ANNA, &EVE][..]), (&ANNA, &[&MAIN]), (&EVE, &[&ANNA]), (&MAIN, &[]), (&EVE, &[])] {
        assert_eq!(same(old, by), None);
    }
    // Two keys that the user has given the same name are two makers, and so are one of
    // the system and one that the user calls the same.
    for (name, other) in [("Anna's programs", &ANNA), ("The system", &MAIN)] {
        let mut keys = keyring();
        let eve = public_key(&EVE);
        keys.add(&file_name(&eve), &file_text(name, &eve)).unwrap();
        for (old, by) in [(other, &EVE), (&EVE, other)] {
            assert_eq!(keys.same_maker(Kind::Package, &public_key(old), &signed(Kind::Package, &[by])), None, "{name}");
        }
    }
}

/// The main key was stolen, and an update that the spare one has signed says that it is
/// for nothing any more.
#[test]
fn what_a_key_from_before_has_signed_goes_on_with_the_others_of_its_maker() {
    let old = Trusted { name: "The system", key: public_key(&MAIN), kinds: &[] };
    let spare = Trusted { name: "The system", key: public_key(&SPARE), kinds: &[Kind::Package] };
    let mut keys = Keyring::of([old, spare].iter());
    let main = public_key(&MAIN);
    let same = |by: &[&[u8; 32]]| keys.same_maker(Kind::Package, &main, &signed(Kind::Package, by));
    assert_eq!(same(&[&SPARE]), Some(known(&SPARE, "The system", false)));
    // The thief is nobody, also for the programs that the key has signed itself.
    assert_eq!(keys.maker(Kind::Package, &sum(), &signed(Kind::Package, &[&MAIN])), Ok(unknown(&MAIN)));
    assert_eq!(same(&[&MAIN]), None);
    assert_eq!(same(&[&EVE]), None);
    assert_eq!(same(&[&MAIN, &SPARE]), Some(known(&SPARE, "The system", false)));
    // And no user is talked into trusting it.
    assert!(keys.add(&file_name(&main), &file_text("Anna's programs", &main)).is_err());
}

#[test]
fn a_file_of_a_key_says_what_it_has_to() {
    let anna = public_key(&ANNA);
    let text = file_text("Anna's programs", &anna);
    assert_eq!(
        text,
        "DuffOS key 1\nname = Anna's programs\nkey = ed25519 ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c\nuse = packages\n"
    );
    assert_eq!(file_name(&anna), "fe812c12f3ab4ce6.txt");
    let add = |file: &str, text: &str| Keyring::default().add(file, text);
    assert_eq!(add("fe812c12f3ab4ce6.txt", &text), Ok(()));
    // Written by hand, on another system, on a volume that knows no small letters.
    assert_eq!(add("FE812C12F3AB4CE6.TXT", &text.replace('\n', "\r\n")), Ok(()));

    let key = key_text(&anna);
    let eve = key_text(&public_key(&EVE));
    for (wrong, why) in [
        (String::new(), "it does not begin like the file of a key"),
        (text.replace("DuffOS key 1", "DuffOS key 2"), "it does not begin like the file of a key"),
        (format!("\n{text}"), "it does not begin like the file of a key"),
        (text.replace("name = Anna's programs", "Anna"), "a line of it is not \"key = value\""),
        (format!("{text}until = 2027-01-01\n"), "it says something that is not known here"),
        (format!("{text}name = Eve\n"), "it says something twice"),
        (format!("{text}key = {eve}\n"), "it says something twice"),
        (text.replace("use = packages\n", ""), "it does not say the name, the key and what the key is for"),
        (text.replace("name = Anna's programs\n", ""), "it does not say the name, the key and what the key is for"),
        (text.replace("packages", "system"), "a key that a user has added counts for packages only"),
        (text.replace("packages", "packages system"), "a key that a user has added counts for packages only"),
        (text.replace("packages", "catalogue"), "a key that a user has added counts for packages only"),
        (text.replace("Anna's programs", "DuffOS"), "its name is not one a maker can have"),
        (text.replace(&key, "ed25519 1234"), "its key is not \"ed25519\" and 64 digits"),
        (text.replace(&key, &key_text(&[0; 32])), "nothing can be signed with its key"),
        // It says that it is another one's.
        (text.replace(&key, &eve), "the file is not named after the key in it"),
    ] {
        assert_eq!(add("fe812c12f3ab4ce6.txt", &wrong), Err(why), "{wrong}");
    }
    for name in ["anna.txt", "fe812c12f3ab4ce6", "fe812c12f3ab4ce6.txt.txt", "fe81 2c12 f3ab 4ce6.txt"] {
        assert_eq!(add(name, &text), Err("the file is not named after the key in it"), "{name}");
    }
}

/// The file of a key does not give a key of the system another name, nor any more
/// than the system gives it.
#[test]
fn what_the_system_says_of_its_keys_stands() {
    let mut keys = keyring();
    let before = keys.clone();
    let bruno = public_key(&BRUNO);
    let error = keys.add(&file_name(&bruno), &file_text("Eve", &bruno)).unwrap_err();
    assert_eq!(error, "the system has a name for this key already");
    assert_eq!(keys, before);
}

/// Whoever has no cryptography learns from the same files whose a key is.
#[test]
fn the_holder_of_a_key_has_the_name_that_the_installer_shows() {
    let anna = public_key(&ANNA);
    let text = file_text("Anna's programs", &anna);
    let asked = |name: &str| (name == file_name(&anna)).then(|| text.clone());
    assert_eq!(holder_of(&anna, false, asked), known(&ANNA, "Anna's programs", true));
    // Nobody trusts Eve, not even with the file of somebody else under the name of her key.
    let eve = public_key(&EVE);
    assert_eq!(holder_of(&eve, false, asked), unknown(&EVE));
    assert_eq!(holder_of(&eve, false, |_| Some(text.clone())), unknown(&EVE));
    // What the system says of its keys goes before a file.
    let tests = OF_TESTS[0].key;
    let renamed = |_: &str| Some(file_text("Eve", &tests));
    assert_eq!(holder_of(&tests, true, renamed), Maker::Known { name: "Test maker".into(), key: tests, added: false });
}

#[test]
fn a_name_is_one_that_can_be_shown_and_mistaken_for_no_other() {
    for good in ["A", "Anna's programs", "Pap\u{e0} & figli, s.r.l.", "123456789012345678901234", "\u{17d}aneta"] {
        assert_eq!(check_maker_name(good), Ok(()), "{good}");
    }
    for (wrong, why) in [
        ("", "A maker needs a name."),
        ("1234567890123456789012345", "This name is too long."),
        (" Anna", "A name cannot begin or end with a blank."),
        ("Anna ", "A name cannot begin or end with a blank."),
        ("Anna\nkey", "This name has a character that cannot be used here."),
        ("Anna\u{ad}", "This name has a character that cannot be used here."),
        ("Anna\u{a0}", "This name has a character that cannot be used here."),
        ("Anna (fe81 2c12)", "This name has a character that cannot be used here."),
        // Letters of another alphabet that look like these.
        ("\u{410}nna", "This name has a character that cannot be used here."),
        ("\u{202e}anna", "This name has a character that cannot be used here."),
        ("DuffOS", "This name would pass for that of the system."),
        ("The duffos team", "This name would pass for that of the system."),
    ] {
        assert_eq!(check_maker_name(wrong), Err(why), "{wrong:?}");
    }
}
