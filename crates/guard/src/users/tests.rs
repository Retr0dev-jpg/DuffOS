use std::string::ToString;
use std::vec::Vec;

use super::*;

const HASH: &str = "$argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaGhhc2hoYXNo";

fn new(name: &str) -> New {
    New { name: name.into(), kind: Kind::Standard, picture: 3, password: Password::Hash(HASH.into()) }
}

fn nothing_there(_: &str) -> bool {
    false
}

/// Anna, who is the administrator, Bruno with a password that was wrong twice,
/// and Eve without one.
fn three() -> Users {
    let mut users = Users::default();
    for name in ["Anna", "Bruno Rossi", "Eve"] {
        users.add(new(name), nothing_there).unwrap();
    }
    users.moving = None;
    users.set_wrong(2, 2).unwrap();
    users.set_password(3, Password::None).unwrap();
    users
}

fn numbers(users: &Users) -> Vec<u16> {
    users.iter().map(|user| user.number).collect()
}

#[test]
fn the_text_is_the_one_that_is_documented() {
    let mut users = three();
    users.leave(3, Files::KeepFor(1)).unwrap();
    let text = users.to_text();
    let expected = "DuffOS users 1\n\
        last = 3\n\
        \n\
        user = 1\nname = Anna\nfolder = anna\nkind = administrator\npicture = 3\n\
        password = $argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaGhhc2hoYXNo\nwrong = 0\n\
        \n\
        user = 2\nname = Bruno Rossi\nfolder = brunoros\nkind = standard\npicture = 3\n\
        password = $argon2id$v=19$m=8,t=1,p=1$c2FsdHNhbHQ$aGFzaGhhc2hoYXNo\nwrong = 2\n\
        \n\
        user = 3\nname = Eve\nfolder = eve\nkind = standard\npicture = 3\npassword = none\nwrong = 0\nleaving = keep for 1\n\
        \n\
        end = 3 users, sum ";
    assert_eq!(&text[..expected.len()], expected);
    assert_eq!(text.len(), expected.len() + 9);
}

#[test]
fn a_list_is_read_as_it_was_written() {
    let mut first = Users::default();
    first.add(new("  Anna "), nothing_there).unwrap();
    let mut lost = three();
    lost.set_password(2, Password::Lost).unwrap();
    let mut leaving = three();
    leaving.leave(2, Files::Delete).unwrap();
    let mut last = Users { moving: None, ..first.clone() };
    last.leave(1, Files::Delete).unwrap();
    for users in [Users::default(), first, three(), lost, leaving, last] {
        assert_eq!(Users::parse(users.to_text().as_bytes()), Ok(users));
    }
}

/// Whatever is missing or changed: it is noticed, and it is no other list. Least
/// of all is it an empty one, which would let everybody in.
#[test]
fn a_damaged_list_is_no_list() {
    let mut users = three();
    users.leave(3, Files::Delete).unwrap();
    for users in [Users::default(), users] {
        let text = users.to_text().into_bytes();
        for length in 0..text.len() {
            assert!(Users::parse(&text[..length]).is_err(), "{length} bytes of it");
            assert!(Users::parse(&text[text.len() - length..]).is_err(), "the last {length} bytes");
        }
        let mut damaged = text.clone();
        for index in 0..text.len() {
            for bit in 0..8 {
                damaged[index] ^= 1 << bit;
                assert!(Users::parse(&damaged).is_err(), "bit {bit} of byte {index}");
                damaged[index] = text[index];
            }
            // A line that is there twice, or not at all.
            damaged.remove(index);
            assert!(Users::parse(&damaged).is_err(), "without byte {index}");
            damaged.insert(index, text[index]);
        }
        // What a disk leaves that was switched off while it wrote.
        for from in (0..text.len()).step_by(64) {
            let mut torn = text.clone();
            torn[from..].fill(0);
            assert!(Users::parse(&torn).is_err(), "zeros from {from}");
        }
        assert!(Users::parse(&[&text[..], &text[..]].concat()).is_err());
        assert!(Users::parse(&[&text[..], b"\n"].concat()).is_err());
    }
}

/// A text with a good sum that says something nobody has written. It takes an
/// error in a program, and even then nobody is let in by it.
#[test]
fn a_list_that_makes_no_sense_is_none() {
    fn with(change: impl Fn(&str) -> String) -> Result<Users, Damage> {
        let text = three().to_text();
        let body = change(&text[..text.rfind("end = ").unwrap()]);
        let count = body.matches("\nuser = ").count();
        Users::parse((body.clone() + &end_line(count, &body)).as_bytes())
    }
    assert_eq!(with(str::to_string), Ok(three()));
    for (from, to) in [
        ("kind = administrator", "kind = standard"),
        ("kind = standard", "kind = king"),
        ("user = 2", "user = 1"),
        ("user = 2", "user = 0"),
        ("user = 2", "user = 256"),
        ("folder = eve", "folder = anna"),
        ("folder = eve", "folder = ../anna"),
        ("folder = eve", "folder = Eve"),
        ("folder = eve", "folder = evelinevel"),
        ("folder = eve", "folder ="),
        ("name = Eve", "name ="),
        ("name = Eve", "name = Eve\u{7}"),
        ("name = Eve\n", ""),
        ("name = Eve\n", "name = Eve\nname = Ada\n"),
        ("password = none", "password = nono"),
        ("password = none\n", ""),
        ("password = none", "password ="),
        ("wrong = 2", "wrong = -2"),
        ("picture = 3", "picture = 300"),
        ("wrong = 2", "wrong = 2\nleaving = tomorrow"),
        ("wrong = 2", "wrong = 2\nmay do = everything"),
        ("last = 3", "last = x"),
        ("last = 3\n", ""),
        ("last = 3", "last = 3\nmoving = 9"),
    ] {
        assert_eq!(with(|text| text.replacen(from, to, 1)), Err(Damage::NoSense), "{from} is {to}");
    }
    assert_eq!(with(|text| text.replacen("users 1", "users 2", 1)), Err(Damage::OtherVersion));
    assert_eq!(with(|text| text.replacen("users 1", "users 1x", 1)), Err(Damage::NotWhole));
    assert_eq!(Damage::OtherVersion.to_string(), "it was written by a later version of DuffOS");
}

#[test]
fn a_folder_is_named_like_its_user_as_far_as_that_goes() {
    let there = ["guest", "guest2"];
    let mut users = Users::default();
    for (name, folder) in [
        ("Anna", "anna"),
        ("ANNA B.", "annab"),
        ("Anna-B", "annab2"),
        ("Maria Grazia Rossi", "mariagra"),
        ("Maria Grazia Bianchi", "mariagr2"),
        ("Zo\u{eb}", "zo"),
        ("\u{674e}\u{5c0f}\u{9f99}", "user"),
        ("...", "user2"),
        ("../x", "x"),
        ("Guest", "guest3"),
        ("007", "007"),
        ("\u{212a}urt", "urt"),
    ] {
        let number = users.add(new(name), |folder| there.contains(&folder)).unwrap();
        let user = users.get(number).unwrap();
        assert_eq!((user.name.as_str(), user.folder.as_str()), (name, folder));
        assert!(is_folder(&user.folder));
    }
    // Many of the same beginning: the number takes more room.
    let folder = folder_for("abcdefghij", |folder| !folder.ends_with("12"));
    assert_eq!(folder, "abcdef12");
}

#[test]
fn a_name_is_one_that_can_be_read_and_told_apart() {
    let mut users = three();
    for (name, error) in [
        ("", UserError::NoName),
        ("  ", UserError::NoName),
        ("a\nkind = administrator", UserError::BadName),
        ("a\u{1b}", UserError::BadName),
        ("ANNA", UserError::NameTaken),
        (" eve ", UserError::NameTaken),
        (&"x".repeat(MAX_NAME_BYTES + 1), UserError::NameTooLong),
    ] {
        let before = users.clone();
        assert_eq!(users.add(new(name), nothing_there), Err(error), "{name:?}");
        assert_eq!(users.rename(2, name), Err(error), "{name:?}");
        assert_eq!(users, before);
    }
    assert!(users.add(new(&"x".repeat(MAX_NAME_BYTES)), nothing_there).is_ok());
    // A new name, and the folder is still the old one. One's own name in other
    // letters is no other one.
    users.rename(2, " Bruno ").unwrap();
    users.rename(1, "ANNA").unwrap();
    assert_eq!(users.get(2).map(|user| (user.name.as_str(), user.folder.as_str())), Some(("Bruno", "brunoros")));
    assert_eq!(users.get(1).unwrap().name, "ANNA");
    assert_eq!(users.rename(9, "Nine"), Err(UserError::NoSuchUser));
}

#[test]
fn the_first_one_is_an_administrator_and_gets_what_is_there() {
    let mut users = Users::default();
    assert_eq!((users.is_empty(), users.len()), (true, 0));
    assert_eq!(users.add(new("Anna"), nothing_there), Ok(1));
    assert_eq!((users.get(1).unwrap().kind, users.moving), (Kind::Administrator, Some(1)));
    assert_eq!(users.add(new("Bruno"), nothing_there), Ok(2));
    assert_eq!((users.get(2).unwrap().kind, users.moving), (Kind::Standard, Some(1)));
    // He cannot go before he has it.
    users.set_kind(2, Kind::Administrator).unwrap();
    assert_eq!(users.leave(1, Files::Delete), Err(UserError::Unfinished));
    users.moving = None;
    assert_eq!(users.leave(1, Files::Delete), Ok(()));
}

#[test]
fn there_is_always_an_administrator() {
    let mut users = three();
    assert_eq!(users.set_kind(1, Kind::Standard), Err(UserError::LastAdministrator));
    assert_eq!(users.leave(1, Files::Delete), Err(UserError::LastAdministrator));
    assert_eq!(users.set_kind(1, Kind::Administrator), Ok(()));
    users.set_kind(2, Kind::Administrator).unwrap();
    assert_eq!(users.leave(1, Files::Delete), Ok(()));
    assert_eq!(users.set_kind(2, Kind::Standard), Err(UserError::LastAdministrator));
    assert_eq!(users.administrators().map(|user| user.number).collect::<Vec<_>>(), [2]);
    for error in [users.set_kind(7, Kind::Standard), users.set_wrong(1, 1), users.set_picture(1, 1)] {
        assert_eq!(error, Err(UserError::NoSuchUser));
    }
}

#[test]
fn files_that_are_kept_go_to_an_administrator() {
    let mut users = three();
    // Anna has allowed it, or nobody is known who has; Bruno is no administrator, whoever he is.
    for allowed_by in [Some(1), None, Some(2), Some(9)] {
        assert_eq!(users.heir(3, allowed_by), Some(1), "{allowed_by:?}");
    }
    assert_eq!(users.heir(1, Some(1)), None, "the last administrator does not go");
    users.set_kind(3, Kind::Administrator).unwrap();
    assert_eq!((users.heir(2, Some(3)), users.heir(2, Some(1))), (Some(3), Some(1)));
    // Anna lets herself be removed: her files are Eve's then, and not Bruno's.
    assert_eq!(users.heir(1, Some(1)), Some(3));
    users.leave(1, Files::KeepFor(3)).unwrap();
    assert_eq!(users.heir(2, Some(1)), Some(3), "who is on the way out gets nothing any more");
}

#[test]
fn who_goes_is_gone_and_keeps_his_number_until_his_files_are() {
    let mut users = three();
    for (number, files) in [(9, Files::Delete), (2, Files::KeepFor(2)), (2, Files::KeepFor(9))] {
        assert_eq!(users.leave(number, files), Err(UserError::NoSuchUser), "{number} {files:?}");
    }
    users.leave(2, Files::KeepFor(3)).unwrap();
    assert_eq!((numbers(&users), users.len()), ([1, 3].to_vec(), 2));
    assert!(users.get(2).is_none());
    // Eve is to get something, so she stays until she has it.
    assert_eq!(users.leave(3, Files::Delete), Err(UserError::Unfinished));
    // His name is free, his folder is not, and nobody gets his number.
    let number = users.add(new("Bruno Rossi"), nothing_there).unwrap();
    assert_eq!((number, users.get(4).unwrap().folder.as_str()), (4, "brunoro2"));
    users.forget(2);
    assert_eq!(users.leave(3, Files::Delete), Ok(()));
    // Not even the next one after that: the disk may still know his password.
    assert_eq!(users.add(new("Ada"), nothing_there), Ok(5));
}

#[test]
fn the_last_one_takes_the_accounts_with_him() {
    let mut users = three();
    users.leave(2, Files::Delete).unwrap();
    users.leave(3, Files::Delete).unwrap();
    assert_eq!(users.leave(1, Files::Delete), Ok(()));
    assert_eq!(users.list[0].leaving, Some(Leaving::Home), "his files are not deleted");
    assert!(users.is_empty());
}

#[test]
fn numbers_go_round_and_never_meet() {
    let mut users = three();
    users.last = MAX_NUMBER - 1;
    assert_eq!(users.add(new("a"), nothing_there), Ok(255));
    // From the beginning again, past those who are there.
    assert_eq!(users.add(new("b"), nothing_there), Ok(4));
    while users.list.len() < MAX_USERS {
        let name = std::format!("user {}", users.list.len());
        users.add(new(&name), nothing_there).unwrap();
    }
    assert_eq!(users.add(new("one more"), nothing_there), Err(UserError::TooManyUsers));
    assert_eq!(Users::parse(users.to_text().as_bytes()), Ok(users));
    // Somebody who goes still has his.
    let mut users = Users { last: 2, ..three() };
    users.leave(3, Files::Delete).unwrap();
    assert_eq!(users.add(new("a"), nothing_there), Ok(4));
}

#[test]
fn only_one_without_a_password_is_let_in_by_himself() {
    let mut users = Users::default();
    assert_eq!(users.signs_in_by_himself(), None);
    users.add(new("Anna"), nothing_there).unwrap();
    assert_eq!(users.signs_in_by_himself(), None);
    users.set_password(1, Password::Lost).unwrap();
    assert_eq!(users.signs_in_by_himself(), None, "a password that is lost is not none");
    users.set_password(1, Password::None).unwrap();
    assert_eq!(users.signs_in_by_himself().map(|user| user.number), Some(1));
    users.add(new("Bruno"), nothing_there).unwrap();
    assert_eq!(users.signs_in_by_himself(), None);
}

#[test]
fn a_password_is_one_that_can_be_kept() {
    assert_eq!(Password::parse("none"), Some(Password::None));
    assert_eq!(Password::parse("lost"), Some(Password::Lost));
    assert_eq!(Password::parse(HASH), Some(Password::Hash(HASH.into())));
    for text in ["", "None", "secret", "$a b", "$a\u{e9}", &("$".to_string() + &"x".repeat(MAX_HASH_BYTES))] {
        assert_eq!(Password::parse(text), None, "{text:?}");
    }
    assert_eq!(Password::None.hash(), None);
    assert_eq!(Password::Hash(HASH.into()).hash(), Some(HASH));
    // There is something to hold a password against, and nothing fits it.
    assert_eq!(Password::Lost.hash(), Some("lost"));
    assert_eq!(std::format!("{:?}", [Password::Hash(HASH.into()), Password::Lost]), "[Hash(..), Lost]");
    // A new one forgets how often the old one was wrong.
    let mut users = three();
    users.set_password(2, Password::None).unwrap();
    assert_eq!(users.get(2).unwrap().wrong, 0);
}
