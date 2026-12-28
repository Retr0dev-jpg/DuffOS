//! The catalogue as whoever uses it sees it: signature, text, and what has to be
//! installed.

use std::collections::{BTreeMap, BTreeSet};

use duffos_catalogue::{
    Catalogue, Item, Keys, MAX_BYTES, MAX_NEEDS, MAX_PROGRAMS, Need, Refused, SYSTEM, Signed, Trouble, date_text, read_date,
    resolve, update_all,
};
use duffos_pack::keys::{Keyring, file_name, file_text};
use duffos_pack::sign::{block as block_of, public_key, sign};
use duffos_pack::{Kind, Sha256, Sum, compare_versions};

/// Stands for the signatures of the packages: a block is good if it is the sum of
/// the text behind a word that only the maker knows.
struct Maker;

const WORD: &[u8] = b"the word of the maker";

fn block(text: &[u8]) -> Vec<u8> {
    [WORD, &Sha256::of(text)].concat()
}

impl Keys for Maker {
    fn vouch(&self, sum: &Sum, block: &[u8]) -> bool {
        block == [WORD, sum].concat()
    }
}

fn read(text: &str) -> Result<Catalogue, Refused> {
    let block = block(text.as_bytes());
    Catalogue::read(&Signed::check(text.as_bytes(), &block, &Maker)?, None)
}

const SUM: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// The example of the documentation, and a few programs more.
fn example() -> String {
    format!(
        "DuffOS catalogue 1\n\
         # Made by hand.\n\
         date = 2027-01-15\n\
         system = 0.8.0, DuffOS-0.8.0.dsu, 7443210, {SUM}\n\
         mood = good\n\
         \n\
         [words]\n\
         name = Words\n\
         version = 1.2.0\n\
         about = Writes letters.\n\
         file = words-1.2.0/words-1.2.0.duff, 412233, {SUM}\n\
         needs = dictionary >= 1.0, system >= 0.8.0\n\
         \n\
         [dictionary]\n\
         name = Dictionary\n\
         version = 1.4\n\
         file = dictionary.duff, 90000, {SUM}\n\
         picture = book\n\
         asks = network, documents\n\
         reaches = api.words.example, *.words.example:443\n"
    )
}

/// A catalogue of programs: id, version, needs.
fn of(programs: &[(&str, &str, &str)]) -> Catalogue {
    let mut text = format!("DuffOS catalogue 1\ndate = 2027-01-15\nsystem = 0.8.0, s.dsu, 1, {SUM}\n");
    for (id, version, needs) in programs {
        text += &format!("[{id}]\nname = {}\nversion = {version}\nfile = {id}.duff, 1000, {SUM}\nneeds = {needs}\n", name(id));
    }
    read(&text).unwrap()
}

/// The name of a program in these tests: its id with a large letter.
fn name(id: &str) -> String {
    id[..1].to_uppercase() + &id[1..]
}

fn installed(programs: &[(&str, &str)]) -> Vec<(String, String)> {
    programs.iter().map(|(id, version)| (id.to_string(), version.to_string())).collect()
}

/// Ids and versions, in the order of installing.
fn told(items: &[Item<'_>]) -> Vec<String> {
    let told = |item: &Item<'_>| match item.replaces {
        Some(old) => format!("{} {} for {old}", item.program.id, item.program.version),
        None => format!("{} {}", item.program.id, item.program.version),
    };
    items.iter().map(told).collect()
}

fn need(id: &str, at_least: Option<&str>) -> Need {
    Need { id: id.into(), at_least: at_least.map(String::from) }
}

// --- The signature and the date ------------------------------------------------

#[test]
fn only_what_the_maker_has_signed_is_read() {
    let text = example();
    let good = block(text.as_bytes());
    assert!(Signed::check(text.as_bytes(), &good, &Maker).is_ok());
    for wrong in [&good[..good.len() - 1], b"", b"DUFFSIGN", &[0xff; 5000]] {
        assert_eq!(Signed::check(text.as_bytes(), wrong, &Maker).unwrap_err(), Refused::NotSigned);
    }
    // The signature of one catalogue is none for another.
    let changed = text.replace("1.2.0", "1.2.1");
    let refused = Signed::check(changed.as_bytes(), &good, &Maker).unwrap_err();
    assert_eq!(refused.to_string(), "The catalogue is not from the maker of DuffOS and is not used.");
    // What is too long is not even added up.
    struct Nobody;
    impl Keys for Nobody {
        fn vouch(&self, _sum: &Sum, _block: &[u8]) -> bool {
            panic!("asked")
        }
    }
    assert_eq!(Signed::check(&vec![b'#'; MAX_BYTES + 1], b"", &Nobody).unwrap_err(), Refused::TooLarge);
    let longest = vec![b'#'; MAX_BYTES];
    assert!(Signed::check(&longest, &block(&longest), &Maker).is_ok());
}

/// The keys of the packages: they count for a catalogue if they are for one.
#[test]
fn a_catalogue_is_vouched_for_by_the_keys_of_the_system() {
    let (anna, bruno) = ([7; 32], [8; 32]);
    let mut keys = Keyring::of_the_system(true);
    let key = public_key(&anna);
    keys.add(&file_name(&key), &file_text("Anna's programs", &key)).unwrap();
    let test_maker = include_str!("../../../tests/keys/test-maker.key");
    let digits = test_maker.lines().find_map(|line| line.strip_prefix("secret = ")).unwrap();
    let test_maker: [u8; 32] = std::array::from_fn(|at| u8::from_str_radix(&digits[2 * at..][..2], 16).unwrap());

    let text = example();
    let sum = Sha256::of(text.as_bytes());
    let signed = |by: &[&[u8; 32]], kind| {
        let block = block_of(&by.iter().map(|secret| sign(secret, kind, &sum)).collect::<Vec<_>>());
        Signed::check(text.as_bytes(), &block, &keys).is_ok()
    };
    assert!(signed(&[&test_maker], Kind::Catalogue));
    assert!(signed(&[&bruno, &test_maker], Kind::Catalogue));
    // Somebody else, also one whose packages the user trusts.
    assert!(!signed(&[&bruno], Kind::Catalogue));
    assert!(!signed(&[&anna], Kind::Catalogue));
    // The right key, and it was for something else.
    assert!(!signed(&[&test_maker], Kind::Package));
    assert!(!signed(&[&test_maker], Kind::System));
    // A right one and a wrong one, and what is no block.
    let mut both = [sign(&test_maker, Kind::Catalogue, &sum), sign(&bruno, Kind::Catalogue, &sum)];
    both[1].bytes[0] ^= 1;
    for wrong in [block_of(&both), block_of(&[]), Vec::new(), [block_of(&both[..1]), vec![0]].concat()] {
        assert_eq!(Signed::check(text.as_bytes(), &wrong, &keys).unwrap_err(), Refused::NotSigned);
    }
    // An ordinary system does not know the maker of the tests.
    let block = block_of(&both[..1]);
    assert!(Signed::check(text.as_bytes(), &block, &Keyring::of_the_system(true)).is_ok());
    assert!(Signed::check(text.as_bytes(), &block, &Keyring::of_the_system(false)).is_err());
}

#[test]
fn an_older_catalogue_hides_nothing() {
    let seen = |date: &str, seen: &str| {
        let text = example().replace("2027-01-15", date);
        let block = block(text.as_bytes());
        Catalogue::read(&Signed::check(text.as_bytes(), &block, &Maker).unwrap(), Some(read_date(seen).unwrap()))
    };
    assert!(seen("2027-01-15", "2027-01-15").is_ok());
    assert!(seen("2027-01-15", "2026-12-31 23:59").is_ok());
    assert!(seen("2027-01-15 14:30", "2027-01-15").is_ok());
    assert_eq!(
        seen("2027-01-15", "2027-01-16").unwrap_err().to_string(),
        "The catalogue is of 2027-01-15, and there was one of 2027-01-16 already. It is not used."
    );
    // Two of one day.
    assert_eq!(
        seen("2027-01-15 09:00", "2027-01-15 14:30").unwrap_err().to_string(),
        "The catalogue is of 2027-01-15 09:00, and there was one of 2027-01-15 14:30 already. It is not used."
    );
}

#[test]
fn dates_are_read_as_they_are_written() {
    for date in ["2027-01-15", "2027-01-15 14:30", "2028-02-29", "9999-12-31 23:59", "2027-01-15 00:01"] {
        assert_eq!(date_text(&read_date(date).unwrap()), date);
    }
    assert_eq!(date_text(&read_date("2027-01-15 00:00").unwrap()), "2027-01-15");
    for wrong in [
        "", "2027", "2027-01", "2027-1-15", "2027-02-29", "2027-13-01", "2027-00-10", "2027-01-00", "27-01-15", "2027-01-15 ",
        "2027-01-15 24:00", "2027-01-15 12", "2027-01-15 12:60", "2027-01-15 1:30", "2027-01-15 12:30:10", "+027-01-15",
        "2027-01-+5", "2027-01-15-1", "2027/01/15", "\u{662}027-01-15", " 2027-01-15",
    ] {
        assert_eq!(read_date(wrong), None, "{wrong:?}");
    }
}

// --- Reading -------------------------------------------------------------------

#[test]
fn a_catalogue_is_read() {
    let catalogue = read(&example()).unwrap();
    assert_eq!(date_text(&catalogue.date), "2027-01-15");
    let system = catalogue.system.as_ref().unwrap();
    assert_eq!((system.version.as_str(), system.file.path.as_str(), system.file.bytes), ("0.8.0", "DuffOS-0.8.0.dsu", 7_443_210));
    assert_eq!(catalogue.programs().map(|program| program.id.as_str()).collect::<Vec<_>>(), ["dictionary", "words"]);
    let words = catalogue.get("words").unwrap();
    assert_eq!((words.name.as_str(), words.version.as_str(), words.about.as_str()), ("Words", "1.2.0", "Writes letters."));
    assert_eq!((words.file.path.as_str(), words.file.bytes), ("words-1.2.0/words-1.2.0.duff", 412_233));
    assert_eq!(words.file.sum, Sha256::of(b"test"));
    assert_eq!(words.needs, [need("dictionary", Some("1.0")), need(SYSTEM, Some("0.8.0"))]);
    let dictionary = catalogue.get("dictionary").unwrap();
    assert_eq!((dictionary.about.as_str(), dictionary.needs.as_slice()), ("", [].as_slice()));
    assert_eq!(catalogue.get("Words"), None);
    // One that says nothing about it is another thing than one that asks for nothing.
    assert_eq!((words.asks.as_deref(), words.reaches.as_deref()), (None, None));
    let asks = (dictionary.asks.as_deref(), dictionary.reaches.as_deref());
    assert_eq!(asks, (Some("network, documents"), Some("api.words.example, *.words.example:443")));

    // The same with the ends of lines of Windows, and with blanks around.
    assert_eq!(read(&example().replace('\n', "\r\n")).unwrap(), catalogue);
    assert_eq!(read(&example().replace('\n', " \n\t ").replace(" = ", "=")).unwrap(), catalogue);
    // The smallest there can be.
    let empty = read("DuffOS catalogue 1\ndate = 2027-01-15").unwrap();
    assert_eq!((empty.programs().len(), &empty.system), (0, &None));
}

#[test]
fn the_newest_system_is_only_new_to_an_older_one() {
    let catalogue = read(&example()).unwrap();
    assert!(catalogue.newer_system("0.7.0").is_some());
    assert!(catalogue.newer_system("0.8.0-test").is_some());
    assert!(catalogue.newer_system("0.8.0").is_none());
    assert!(catalogue.newer_system("0.10.0").is_none());
}

#[test]
fn a_system_leaves_out_what_it_has_itself() {
    let mut catalogue = read(&example()).unwrap();
    let before: Vec<String> = catalogue.programs().map(|program| program.id.clone()).collect();
    assert!(before.len() > 1 && before.contains(&"words".into()), "{before:?}");
    catalogue.leave_out(|id| id == "words");
    assert!(catalogue.get("words").is_none());
    assert_eq!(catalogue.programs().len(), before.len() - 1);
    // The version of the system has it, and that is good enough for whoever needs it.
    let installed = [("words".into(), "9.0.0".into())];
    assert!(catalogue.updates(&installed).is_empty());
}

/// Each with the line that is wrong, and why.
#[test]
fn what_is_wrong_is_named_with_its_line() {
    let why = |text: &str| match read(text) {
        Err(Refused::Line { line, why }) => (line, why),
        other => panic!("{other:?} for\n{text}"),
    };
    // The whole text.
    for (text, line, reason) in [
        ("", 1, "it does not begin like a catalogue"),
        ("DuffOS catalogue", 1, "it does not begin like a catalogue"),
        ("DuffOS catalogue one\ndate = 2027-01-15", 1, "it does not begin like a catalogue"),
        ("\nDuffOS catalogue 1\ndate = 2027-01-15", 1, "it does not begin like a catalogue"),
        ("<html>404 Not Found</html>", 1, "it does not begin like a catalogue"),
        ("DuffOS catalogue 1\n", 1, "it has no date"),
        ("DuffOS catalogue 1\n[words]\nname = Words\nversion = 1\ndate = 2027-01-15", 2, "the program has no file"),
    ] {
        assert_eq!(why(text), (line, reason), "{text:?}");
    }
    // The example with one place changed.
    let changed = |old: &str, new: &str| {
        let text = example();
        assert!(text.contains(old), "{old:?}");
        why(&text.replacen(old, new, 1))
    };
    let package = format!("words-1.2.0/words-1.2.0.duff, 412233, {SUM}");
    let long = |sign: &str, count| sign.repeat(count);
    let not_a_file = "a file is not written as path, length, SHA-256";
    let no_length = "the length of the file is not one a file can have";
    let no_sum = "the sum of the file is not a SHA-256 of 64 digits";
    let outside = "the path of the file is not one inside the folder of the catalogue";
    let character = "the path of the file has a character that is not allowed there";
    let no_id = "this cannot be the id of a program";
    let no_needs = "what it needs is not a list like \"dictionary >= 1.0, system >= 0.8.0\"";
    let no_version = "the version is not made of letters, digits, \".\", \"-\" and \"+\"";
    for (old, new, line, reason) in [
        ("date = 2027-01-15", "date = 15.1.2027", 3, "this is not a date like 2027-01-15 or 2027-01-15 14:30"),
        ("mood = good", "mood", 5, "a line of it is not \"key = value\""),
        ("mood = good", "date = 2027-01-15", 5, "a key is there twice"),
        ("system = 0.8.0, ", "system = ", 4, not_a_file),
        ("system = 0.8.0, DuffOS-0.8.0.dsu, 7443210, ", "system = ", 4, "the system is not written as version, path, length, SHA-256"),
        ("system = 0.8.0", "system = 0/8", 4, no_version),
        ("DuffOS-0.8.0.dsu", "DuffOS-0.8.0.duff", 4, "the file does not end as it has to"),
        ("[words]", "[words", 7, no_id),
        ("[words]", "[Words]", 7, no_id),
        ("[words]", "[]", 7, no_id),
        ("[words]", "[system]", 7, no_id),
        ("[words]", "[../words]", 7, no_id),
        ("[dictionary]", "[words]", 14, "two programs have the same id"),
        ("name = Words", "name = DICTIONARY", 14, "two programs have the same name"),
        ("name = Words\n", "", 7, "the program has no name"),
        ("version = 1.2.0\n", "", 7, "the program has no version"),
        ("name = Words", "name = ../Words", 8, "the name of the program cannot be the name of a folder"),
        ("name = Words", "name =", 8, "the name of the program cannot be the name of a folder"),
        ("name = Words", "name = Words\nname = Words", 9, "a key is there twice"),
        ("version = 1.2.0", "version = ..", 9, no_version),
        ("Writes letters.", &long("Writes letters. ", 13), 10, "the line about the program is too long, or not text"),
        ("Writes letters.", "Writes\u{1b}[2Jletters.", 10, "the line about the program is too long, or not text"),
        (&package, "words.duff", 11, not_a_file),
        (&package, &format!("{package}, 1"), 11, not_a_file),
        ("412233", "0", 11, no_length),
        ("412233", "+412233", 11, no_length),
        ("412233", "-1", 11, no_length),
        ("412233", "", 11, no_length),
        ("412233", "99999999999999999999999", 11, no_length),
        ("412233", "1099511627777", 11, no_length),
        (&package, &format!("words.duff, 1, {}", &SUM[1..]), 11, no_sum),
        (&package, &format!("words.duff, 1, {}", &SUM[2..]), 11, no_sum),
        (&package, &format!("words.duff, 1, {SUM}00"), 11, no_sum),
        (&package, &format!("words.duff, 1, +{}", &SUM[1..]), 11, no_sum),
        (&package, &format!("words.duff, 1, \u{e9}{}", &SUM[2..]), 11, no_sum),
        ("words-1.2.0/words", "../words", 11, outside),
        ("words-1.2.0/words", "a/../../words", 11, outside),
        ("words-1.2.0/words", "./words", 11, outside),
        ("words-1.2.0/words", "/words", 11, outside),
        ("words-1.2.0/words", "//elsewhere.example/words", 11, outside),
        ("words-1.2.0/words", "a//words", 11, outside),
        ("words-1.2.0/words", "http://elsewhere.example/words", 11, character),
        ("words-1.2.0/words", "a/%2e%2e/words", 11, character),
        ("words-1.2.0/words", "a\\words", 11, character),
        ("words-1.2.0/words", "a?words", 11, character),
        ("words-1.2.0/words", "a#words", 11, character),
        ("words-1.2.0/words", "a b/words", 11, character),
        ("words-1.2.0/words", &long("words/", 40), 11, "the path of the file is too long, or empty"),
        ("words-1.2.0/words-1.2.0.duff", "", 11, "the path of the file is too long, or empty"),
        ("words-1.2.0.duff", "words-1.2.0.exe", 11, "the file does not end as it has to"),
        ("words-1.2.0.duff", ".duff", 11, "the file does not end as it has to"),
        ("dictionary >= 1.0", "dictionary = 1.0", 12, no_needs),
        ("dictionary >= 1.0", "dictionary > 1.0", 12, no_needs),
        ("dictionary >= 1.0", "dictionary >=", 12, no_needs),
        ("dictionary >= 1.0", "dictionary >= 1.0 2.0", 12, no_needs),
        ("dictionary >= 1.0", "", 12, no_needs),
        ("dictionary >= 1.0", "Dictionary >= 1.0", 12, no_needs),
        ("dictionary >= 1.0", "dictionary, dictionary >= 1.0", 12, "it needs the same thing twice"),
        ("dictionary >= 1.0", "words", 12, "it needs itself"),
        ("network, documents", &long("files, ", 1200), 19, "what the program asks for is too long, or not text"),
        ("reaches = ", "asks = ", 20, "a key is there twice"),
    ] {
        assert_eq!(changed(old, new), (line, reason), "{old:?} -> {new:?}");
    }
    let many: Vec<String> = (0..=MAX_NEEDS).map(|number| format!("p{number}")).collect();
    assert_eq!(changed("dictionary >= 1.0, system >= 0.8.0", &many.join(",")), (12, "it needs too many things"));

    // What is no text: the line of the first byte that is none.
    let mut text = example().into_bytes();
    let place = example().find("letters").unwrap();
    text[place] = 0xff;
    let good = block(&text);
    let refused = Catalogue::read(&Signed::check(&text, &good, &Maker).unwrap(), None).unwrap_err();
    assert_eq!(refused.to_string(), "The catalogue cannot be used. Line 10: it is not text.");
    // A later format.
    assert_eq!(read("DuffOS catalogue 2\nanything").unwrap_err(), Refused::Format(2));
}

#[test]
fn a_catalogue_has_an_end() {
    let of = |count: usize| {
        let mut text = String::from("DuffOS catalogue 1\ndate = 2027-01-15\n");
        for number in 0..count {
            text += &format!("[p{number}]\nname = P{number}\nversion = 1\nfile = p.duff, 1, {SUM}\n");
        }
        read(&text)
    };
    assert_eq!(of(MAX_PROGRAMS).unwrap().programs().len(), MAX_PROGRAMS);
    let line = 3 + 4 * MAX_PROGRAMS;
    assert_eq!(of(MAX_PROGRAMS + 1).unwrap_err(), Refused::Line { line, why: "there are too many programs" });
}

// --- What has to be installed ----------------------------------------------------

#[test]
fn what_is_needed_comes_first() {
    let catalogue = of(&[
        ("words", "1.2", "dictionary >= 1.0, fonts"),
        ("dictionary", "1.4", "fonts >= 2"),
        ("fonts", "2.0", "system >= 0.8.0"),
        ("clock", "3", ""),
    ]);
    let order = |there: &[(&str, &str)], wanted| told(&resolve(&catalogue, &installed(there), "0.8.0", wanted).unwrap());
    assert_eq!(order(&[], "words"), ["fonts 2.0", "dictionary 1.4", "words 1.2"]);
    assert_eq!(order(&[], "clock"), ["clock 3"]);
    // What is there and new enough stays, also if there is a newer one.
    assert_eq!(order(&[("dictionary", "1.0")], "words"), ["fonts 2.0", "words 1.2"]);
    assert_eq!(order(&[("dictionary", "1.0"), ("fonts", "1")], "words"), ["words 1.2"]);
    // What is there and too old is replaced, with what the new one needs in front.
    assert_eq!(
        order(&[("dictionary", "0.9"), ("fonts", "1.9")], "words"),
        ["fonts 2.0 for 1.9", "dictionary 1.4 for 0.9", "words 1.2"]
    );
    // An older version of what was asked for, the same one, and a later one.
    assert_eq!(order(&[("words", "1.1"), ("dictionary", "1.4"), ("fonts", "2")], "words"), ["words 1.2 for 1.1"]);
    assert_eq!(order(&[("words", "1.2.0")], "words"), [] as [&str; 0]);
    assert_eq!(order(&[("words", "1.10")], "words"), [] as [&str; 0]);
    // A version that somebody has written into the registry by hand.
    assert_eq!(order(&[("clock", "\u{1f552} ..//")], "clock"), [] as [&str; 0]);
    assert_eq!(order(&[("clock", "")], "clock"), [] as [&str; 0]);
}

#[test]
fn two_that_need_different_versions_of_one_thing() {
    // The first is content with what is there, the second is not. What is there is
    // replaced once, before the second one.
    let catalogue = of(&[
        ("letter", "1", "words, mail"),
        ("words", "1", "dictionary >= 1"),
        ("mail", "1", "dictionary >= 3"),
        ("dictionary", "3.1", ""),
    ]);
    let there = installed(&[("dictionary", "2")]);
    assert_eq!(
        told(&resolve(&catalogue, &there, "0.8.0", "letter").unwrap()),
        ["words 1", "dictionary 3.1 for 2", "mail 1", "letter 1"]
    );
    // Nothing that can be had will do for the second one.
    let catalogue = of(&[
        ("letter", "1", "words, mail"),
        ("words", "1", "dictionary >= 1"),
        ("mail", "1", "dictionary >= 4"),
        ("dictionary", "3.1", ""),
    ]);
    let trouble = resolve(&catalogue, &there, "0.8.0", "letter").unwrap_err();
    assert_eq!(trouble, Trouble::TooOld { of: "Mail".into(), need: need("dictionary", Some("4")), has: "3.1".into() });
    assert_eq!(trouble.to_string(), "Mail needs at least version 4 of \"dictionary\", and the catalogue only has version 3.1.");
    // If the one that is there is newer than the catalogue has it, it will do.
    assert_eq!(
        told(&resolve(&catalogue, &installed(&[("dictionary", "4.0")]), "0.8.0", "letter").unwrap()),
        ["words 1", "mail 1", "letter 1"]
    );
}

#[test]
fn a_program_that_is_gone() {
    let catalogue = of(&[("words", "2", "dictionary >= 2"), ("letter", "1", "words"), ("clock", "1", "")]);
    let trouble = |there: &[(&str, &str)], wanted| resolve(&catalogue, &installed(there), "0.8.0", wanted).unwrap_err();
    assert_eq!(trouble(&[], "mail"), Trouble::Unknown("mail".into()));
    assert_eq!(trouble(&[], "mail").to_string(), "mail is not in the catalogue.");
    let gone = need("dictionary", Some("2"));
    assert_eq!(trouble(&[], "letter"), Trouble::NotFound { of: "Words".into(), need: gone.clone(), installed: None });
    assert_eq!(
        trouble(&[], "letter").to_string(),
        "Words needs \"dictionary\", which is not installed and not in the catalogue."
    );
    let too_old = trouble(&[("dictionary", "1")], "letter");
    assert_eq!(too_old, Trouble::NotFound { of: "Words".into(), need: gone, installed: Some("1".into()) });
    assert_eq!(
        too_old.to_string(),
        "Words needs at least version 2 of \"dictionary\". Version 1 is installed, and the catalogue does not have that program."
    );
    // It is still on this computer, new enough: then nothing is missing.
    let there = installed(&[("dictionary", "2.5"), ("clock", "0.9")]);
    assert_eq!(told(&resolve(&catalogue, &there, "0.8.0", "letter").unwrap()), ["words 2", "letter 1"]);
    // Nobody offers a newer one, and nothing is done to it.
    assert_eq!(catalogue.gone(&there), ["dictionary"]);
    let updates: Vec<_> = catalogue.updates(&there).iter().map(|update| (update.program.id.clone(), update.installed)).collect();
    assert_eq!(updates, [("clock".to_string(), "0.9")]);
}

#[test]
fn programs_that_need_one_another() {
    let catalogue = of(&[
        ("start", "1", "one"),
        ("one", "1", "two"),
        ("two", "1", "three"),
        ("three", "1", "one >= 0.5"),
        ("pair", "2", "other >= 2"),
        ("other", "2", "pair >= 1"),
    ]);
    let trouble = resolve(&catalogue, &[], "0.8.0", "start").unwrap_err();
    assert_eq!(trouble, Trouble::Circle(["One", "Two", "Three"].map(String::from).into()));
    assert_eq!(trouble.to_string(), "These programs need one another, so that none of them can be installed: One, Two, Three.");
    assert_eq!(resolve(&catalogue, &[], "0.8.0", "pair").unwrap_err(), Trouble::Circle(["Pair", "Other"].map(String::from).into()));
    // Where one of them is there already there is a first step.
    let there = installed(&[("pair", "1"), ("other", "1")]);
    assert_eq!(told(&resolve(&catalogue, &there, "0.8.0", "pair").unwrap()), ["other 2 for 1", "pair 2 for 1"]);
}

#[test]
fn a_program_for_a_later_system() {
    let catalogue = of(&[("words", "1", "fonts"), ("fonts", "1", "system >= 0.8.0"), ("far", "1", "system >= 0.9")]);
    let trouble = |wanted| resolve(&catalogue, &[], "0.7.2", wanted).unwrap_err();
    assert_eq!(trouble("words").to_string(), "Fonts needs at least DuffOS 0.8.0, and this is DuffOS 0.7.2. Update DuffOS first.");
    assert_eq!(trouble("far").to_string(), "Far needs at least DuffOS 0.9, which is not there yet. This is DuffOS 0.7.2.");
    assert!(resolve(&catalogue, &[], "0.8", "words").is_ok());
    // Whoever has installed the program already does not get it again.
    assert_eq!(resolve(&catalogue, &installed(&[("words", "1")]), "0.7.2", "words").unwrap(), []);
}

#[test]
fn everything_is_brought_up_to_date_that_can_be() {
    let catalogue = of(&[
        ("clock", "2", "system >= 0.9"),
        ("dictionary", "3", ""),
        ("letter", "2", "words >= 2, clock >= 2"),
        ("peek", "5", ""),
        ("words", "2", "dictionary >= 3, stamps"),
        ("stamps", "1", ""),
    ]);
    let there = installed(&[("letter", "1"), ("words", "1"), ("clock", "1"), ("dictionary", "1"), ("peek", "5"), ("mine", "7")]);
    let (items, stay) = update_all(&catalogue, &there, "0.8.0");
    // Letter comes first and asks for Words. That goes back when it turns out that
    // the clock Letter needs cannot be had; Words then gets on the list by itself.
    assert_eq!(told(&items), ["dictionary 3 for 1", "stamps 1", "words 2 for 1"]);
    let stay: Vec<String> = stay.iter().map(|(update, why)| format!("{} {}: {why}", update.program.id, update.installed)).collect();
    let why = "Clock needs at least DuffOS 0.9, which is not there yet. This is DuffOS 0.8.0.";
    assert_eq!(stay, [format!("letter 1: {why}"), format!("clock 1: {why}")]);
    let (items, stay) = update_all(&catalogue, &there, "0.9");
    assert_eq!(told(&items), ["dictionary 3 for 1", "stamps 1", "words 2 for 1", "clock 2 for 1", "letter 2 for 1"]);
    assert_eq!(stay, []);
}

#[test]
fn a_chain_as_long_as_a_catalogue() {
    let mut text = String::from("DuffOS catalogue 1\ndate = 2027-01-15\n");
    for number in 0..MAX_PROGRAMS {
        text += &format!("[p{number}]\nname=P{number}\nversion=1\nfile=p.duff,1,{SUM}\nneeds=p{}\n", (number + 1) % MAX_PROGRAMS);
    }
    let circle = read(&text).unwrap();
    match resolve(&circle, &[], "0.8.0", "p7").unwrap_err() {
        Trouble::Circle(names) => assert_eq!((names.len(), names[0].as_str()), (MAX_PROGRAMS, "P7")),
        other => panic!("{other}"),
    }
    let there = installed(&[("p0", "1")]);
    let items = resolve(&circle, &there, "0.8.0", "p1").unwrap();
    assert_eq!((items.len(), items[0].program.id.as_str()), (MAX_PROGRAMS - 1, "p4095"));
}

// --- By dice -------------------------------------------------------------------

/// Numbers that are the same at each run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

/// Random catalogues on random computers. An order has to be one the Installer can
/// follow, with nothing in it that is not needed; and where there is none, there
/// has to be none.
#[test]
fn an_order_is_right_or_there_is_none() {
    let mut dice = Dice(0x5eed_0119);
    let (mut orders, mut troubles, mut circles, mut longest) = (0, 0, 0, 0);
    for round in 0..30_000 {
        let count = 2 + dice.below(8);
        let ids: Vec<String> = (0..count).map(|number| format!("p{number}")).collect();
        let mut programs = Vec::new();
        for (number, id) in ids.iter().enumerate() {
            let mut needs = Vec::new();
            for (other, needed) in ids.iter().enumerate() {
                // Mostly needs that go one way, so that not everything is a circle.
                let likely = if other > number { 35 } else { 3 };
                if other != number && dice.below(100) < likely {
                    needs.push(match dice.below(3) {
                        0 => needed.clone(),
                        _ => format!("{needed} >= {}", 1 + dice.below(4)),
                    });
                }
            }
            if dice.below(12) == 0 {
                needs.push(format!("system >= {}", dice.below(3)));
            }
            // Some are needed and not in the catalogue.
            if dice.below(12) > 0 {
                programs.push((id.clone(), (2 + dice.below(4)).to_string(), needs.join(", ")));
            }
        }
        let listed: Vec<(&str, &str, &str)> = programs.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str())).collect();
        let catalogue = of(&listed);
        let mut there = Vec::new();
        for id in &ids {
            if dice.below(3) == 0 {
                there.push((id.clone(), dice.below(5).to_string()));
            }
        }
        let system = "1";
        let wanted = &ids[dice.below(count)];

        // What can be there in the end, found in another way: beginning with what is
        // there, everything of which all the needs are met, until there is nothing
        // more. Versions only grow, so nothing that is met is ever lost.
        let mut possible: BTreeMap<&str, &str> = there.iter().map(|(id, version)| (id.as_str(), version.as_str())).collect();
        let met = |need: &Need, there: &BTreeMap<&str, &str>| match need.id.as_str() {
            SYSTEM => need.is_met_by(system),
            id => there.get(id).is_some_and(|version| need.is_met_by(version)),
        };
        let mut grows = true;
        while grows {
            grows = false;
            for program in catalogue.programs() {
                let newer = possible.get(program.id.as_str()).is_none_or(|old| compare_versions(old, &program.version).is_lt());
                if newer && program.needs.iter().all(|need| met(need, &possible)) {
                    possible.insert(&program.id, &program.version);
                    grows = true;
                }
            }
        }
        let can_be = catalogue
            .get(wanted)
            .is_some_and(|program| possible.get(wanted.as_str()).is_some_and(|version| compare_versions(version, &program.version).is_ge()));

        match resolve(&catalogue, &there, system, wanted) {
            Ok(items) => {
                assert!(can_be, "round {round}");
                orders += 1;
                longest = longest.max(items.len());
                // Installed one after the other, as the Installer does it, all of
                // them or all but one.
                let install = |left_out: Option<usize>| {
                    let mut now: BTreeMap<&str, &str> = there.iter().map(|(id, version)| (id.as_str(), version.as_str())).collect();
                    for (at, item) in items.iter().enumerate().filter(|(at, _)| Some(*at) != left_out) {
                        if !item.program.needs.iter().all(|need| met(need, &now)) {
                            return Err(at);
                        }
                        assert_eq!(item.replaces, now.insert(&item.program.id, &item.program.version), "round {round}");
                    }
                    let newest = catalogue.get(wanted).unwrap();
                    match now.get(wanted.as_str()) {
                        Some(version) if compare_versions(version, &newest.version).is_ge() => Ok(()),
                        _ => Err(items.len()),
                    }
                };
                assert_eq!(install(None), Ok(()), "round {round}: {:?}", told(&items));
                for at in 0..items.len() {
                    assert!(install(Some(at)).is_err(), "round {round}: nobody needs number {at} of {:?}", told(&items));
                }
            }
            Err(trouble) => {
                assert!(!can_be, "round {round}: {trouble}");
                troubles += 1;
                if let Trouble::Circle(names) = &trouble {
                    circles += 1;
                    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
                }
            }
        }

        // And all of them together.
        let (items, stay) = update_all(&catalogue, &there, system);
        let mut now: BTreeMap<&str, &str> = there.iter().map(|(id, version)| (id.as_str(), version.as_str())).collect();
        for (at, item) in items.iter().enumerate() {
            assert!(item.program.needs.iter().all(|need| met(need, &now)), "round {round}");
            now.insert(&item.program.id, &item.program.version);
            // What was not installed comes only for something that comes behind it, and not
            // for a program that has to stay as it is.
            let is_for = |later: &Item<'_>| later.program.needs.iter().any(|need| need.id == item.program.id);
            assert!(item.replaces.is_some() || items[at + 1..].iter().any(is_for), "round {round}: {:?}", told(&items));
        }
        for update in catalogue.updates(&there) {
            let stays = stay.iter().any(|(other, _)| other.program.id == update.program.id);
            let newest = |there: &BTreeMap<&str, &str>| there[update.program.id.as_str()] == update.program.version;
            assert_eq!((newest(&now), newest(&possible)), (!stays, !stays), "round {round}: {}", update.program.id);
        }
    }
    println!("{orders} orders, the longest of {longest}, {troubles} troubles, {circles} of them circles");
    assert!(orders > 8000 && troubles > 3000 && circles > 300 && longest > 5);
}

/// A catalogue with signs changed, left out and put in, and cut off anywhere: read
/// or refused, and what is read can be used.
#[test]
fn a_damaged_catalogue_is_refused_or_in_order() {
    let mut dice = Dice(0x5eed_0219);
    let good = example();
    let mut texts: Vec<Vec<u8>> = (0..good.len()).map(|end| good.as_bytes()[..end].to_vec()).collect();
    for _ in 0..200_000 {
        let mut text = good.clone().into_bytes();
        for _ in 0..1 + dice.below(4) {
            let place = dice.below(text.len());
            match dice.below(5) {
                0 => text[place] ^= 1 << dice.below(8),
                1 => {
                    text.remove(place);
                }
                2 => text.insert(place, b"\n=[],.>/#% \r\0"[dice.below(13)]),
                3 => {
                    let other = dice.below(text.len());
                    text.swap(place, other);
                }
                // A piece of it once more.
                _ => {
                    let end = (place + dice.below(80)).min(text.len());
                    let piece = text[place..end].to_vec();
                    let at = dice.below(text.len());
                    text.splice(at..at, piece);
                }
            }
        }
        texts.push(text);
    }
    let (mut read, mut refused) = (0, 0);
    for text in &texts {
        let block = block(text);
        let signed = Signed::check(text, &block, &Maker).unwrap();
        match Catalogue::read(&signed, None) {
            Ok(catalogue) => {
                read += 1;
                let mut names = BTreeSet::new();
                for program in catalogue.programs() {
                    assert!(duffos_pack::is_id(&program.id) && duffos_pack::is_version(&program.version));
                    assert_eq!(duffos_pack::check_program_name(&program.name), Ok(()));
                    assert!(names.insert(program.name.to_lowercase()));
                    let folders: Vec<&str> = program.file.path.split('/').collect();
                    assert!(!folders.contains(&"..") && !folders.contains(&"") && program.file.path.ends_with(".duff"));
                    let _ = resolve(&catalogue, &[], "0.8.0", &program.id);
                }
            }
            Err(Refused::Line { line, why }) => {
                refused += 1;
                let lines = text.iter().filter(|&&byte| byte == b'\n').count() + 1;
                assert!((1..=lines).contains(&line), "line {line} of {lines}: {why}");
            }
            Err(Refused::Format(format)) => assert_ne!(format, 1),
            Err(other) => panic!("{other}"),
        }
    }
    println!("{read} read, {refused} refused");
    assert!(read > 20_000 && refused > 50_000);
}
