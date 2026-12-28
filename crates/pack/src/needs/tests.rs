//! Tests of what a program needs: the line itself, a package that is refused for it, and
//! what is said about the programs that need another one.

use super::*;
use crate::install::tests::{Fake, check, cut_at_every_step, description, program, put_on, reader, refused};
use crate::install::{Refusal, System, install, installed, recover, uninstall};
use crate::{Description, PackError, build, description_text, read_head};

fn need(id: &str, at_least: Option<&str>) -> Need {
    Need { id: id.into(), at_least: at_least.map(String::from) }
}

/// The package of a program that needs this.
fn needing(id: &str, name: &str, version: &str, needs: &str) -> Vec<u8> {
    let description = Description { needs: Need::list(needs).unwrap(), ..description(id, name, version) };
    build(&description, &[(&format!("{id}.app"), &program(id, name, version, true))]).unwrap()
}

/// Whose names are told when the program with this id goes, or is replaced by this version.
fn told(system: &mut Fake, id: &str, version: Option<&str>) -> Vec<String> {
    left_without(&installed(system), id, version).iter().map(|program| program.name.clone()).collect()
}

#[test]
fn a_list_is_written_as_it_is_read() {
    for (text, needs) in [
        ("", vec![]),
        ("dictionary", vec![need("dictionary", None)]),
        ("dictionary >= 1.0, system >= 0.8.0", vec![need("dictionary", Some("1.0")), need(SYSTEM, Some("0.8.0"))]),
    ] {
        assert_eq!(Need::list(text), Ok(needs.clone()));
        assert_eq!(Need::text(&needs), text);
    }
    assert_eq!(Need::list(" a>=1 ,b ").map(|needs| Need::text(&needs)), Ok("a >= 1, b".into()));
    // The longest list there can be has room in a value of the registry.
    let id = |number: usize| format!("{}{number:02}", "i".repeat(crate::MAX_ID_BYTES - 2));
    let version = "1".repeat(crate::MAX_VERSION_BYTES);
    let most: Vec<Need> = (0..MAX_NEEDS).map(|number| need(&id(number), Some(&version))).collect();
    assert_eq!(Need::list(&Need::text(&most)), Ok(most.clone()));
    assert!(duffos_registry::Value::Text(Need::text(&most)).check().is_ok());
}

#[test]
fn a_package_says_what_it_needs() {
    let package = needing("words", "Words", "1.0", "dictionary >= 1.0, system");
    let head = read_head(package.len() as u64, reader(&package)).unwrap();
    assert_eq!(head.description.needs, [need("dictionary", Some("1.0")), need(SYSTEM, None)]);
    assert!(description_text(&head.description).ends_with("\nneeds = dictionary >= 1.0, system\n"));
    // Whoever needs nothing says nothing, and the package is what it always was.
    assert!(!description_text(&description("words", "Words", "1.0")).contains("needs"));

    // What cannot be used is a sentence, whoever has made the package.
    let wrong = |needs: Vec<Need>| {
        let description = Description { needs, ..description("words", "Words", "1.0") };
        build(&description, &[("words.app", b"")]).unwrap_err()
    };
    for (needs, why) in [
        (vec![need("words", None)], "it needs itself"),
        (vec![need("words", Some("0.9"))], "it needs itself"),
        (vec![need("dictionary", Some("the last one"))], NO_LIST),
        (vec![need("dictionary", Some(""))], NO_LIST),
        (vec![need("Dictionary", None)], NO_LIST),
        (vec![need("a, b", None)], NO_LIST),
        (vec![need("a", Some("1, b"))], NO_LIST),
        (vec![need("a", None), need("a", Some("1"))], "it needs the same thing twice"),
        ((0..=MAX_NEEDS).map(|number| need(&format!("a{number}"), None)).collect(), "it needs too many things"),
    ] {
        assert_eq!(wrong(needs), PackError::Description(why));
    }
}

/// The same where nobody has looked at it before: the head of a package is made by hand.
#[test]
fn a_package_that_needs_nonsense_is_refused() {
    let code = program("words", "Words", "1.0", true);
    let made = |needs: &str| {
        let text = description_text(&description("words", "Words", "1.0")) + needs;
        let mut package = crate::head(&text, &[("words.app", code.len() as u64, crate::Sha256::of(&code))]);
        package.extend_from_slice(&code);
        package
    };
    assert!(put_on(&mut Fake::new(), &made("needs = \n")).is_ok());
    for (needs, why) in [
        ("needs = words\n", "it needs itself"),
        ("needs = dictionary >= \u{1F4A3}\n", NO_LIST),
        ("needs = dictionary >= 1.0 >= 2.0\n", NO_LIST),
        ("needs = ,\n", NO_LIST),
        ("needs = a\nneeds = b\n", "a key is there twice"),
        ("needs =\nneeds = b\n", "a key is there twice"),
    ] {
        let said = refused(&Fake::new(), &made(needs), |refusal| matches!(refusal, Refusal::Package(_)));
        assert_eq!(said, format!("what it says about its program cannot be used: {why}"));
    }
}

#[test]
fn a_package_is_refused_as_long_as_something_is_missing() {
    let words = needing("words", "Words", "1.0", "dictionary >= 1.1, fonts, system >= 0.7.0");
    let mut fake = Fake::new();
    let is_needs = |refusal: &Refusal| matches!(refusal, Refusal::Needs(_));
    assert_eq!(refused(&fake, &words, is_needs), "something it needs is missing: \"dictionary\" (version 1.1 or later), \"fonts\"");
    put_on(&mut fake, &needing("fonts", "Fonts", "0.1", "")).unwrap();
    put_on(&mut fake, &needing("dictionary", "Dictionary", "1.0", "")).unwrap();
    assert_eq!(
        refused(&fake, &words, is_needs),
        "something it needs is missing: Dictionary (version 1.1 or later; 1.0 is installed)"
    );
    put_on(&mut fake, &needing("dictionary", "Dictionary", "1.10", "")).unwrap();
    put_on(&mut fake, &words).unwrap();
    assert_eq!(fake.value("system/installed/words/needs").as_deref(), Some("dictionary >= 1.1, fonts, system >= 0.7.0"));
    assert_eq!(fake.value("system/installed/fonts/needs"), None);
    // The next version needs nothing any more, and the registry forgets it.
    put_on(&mut fake, &needing("words", "Words", "1.1", "")).unwrap();
    assert_eq!(fake.value("system/installed/words/needs"), None);

    // DuffOS itself, and what belongs to it.
    let new = needing("words", "Words", "2.0", "system >= 0.8.0, notepad >= 0.7.1, explorer >= 0.7.0, prompt");
    assert_eq!(
        refused(&fake, &new, is_needs),
        "something it needs is missing: DuffOS (version 0.8.0 or later; this is 0.7.0), Notepad (version 0.7.1 or later; 0.7.0 is installed)"
    );
}

/// Two programs that need each other: neither can be the first. If one of them came
/// without the other once, they are both there, and nobody goes round in the circle.
#[test]
fn programs_that_need_each_other() {
    let (words, dictionary) = (needing("words", "Words", "2", "dictionary"), needing("dictionary", "Dictionary", "2", "words"));
    let mut fake = Fake::new();
    for (package, what) in [(&words, "\"dictionary\""), (&dictionary, "\"words\"")] {
        let said = refused(&fake, package, |refusal| matches!(refusal, Refusal::Needs(_)));
        assert_eq!(said, format!("something it needs is missing: {what}"));
    }
    for package in [&needing("words", "Words", "1", ""), &dictionary, &words] {
        put_on(&mut fake, package).unwrap();
    }
    assert_eq!(told(&mut fake, "words", None), ["Dictionary"]);
    assert_eq!(told(&mut fake, "dictionary", None), ["Words"]);
    // Both can go, one after the other.
    uninstall(&mut fake, "words", None).unwrap();
    assert_eq!(told(&mut fake, "words", None), ["Dictionary"]);
    uninstall(&mut fake, "dictionary", None).unwrap();
    assert_eq!(fake.keys("system"), [""; 0]);
}

#[test]
fn who_needs_a_program_is_told_before_it_goes_or_gets_older() {
    let mut fake = Fake::new();
    let dictionary = |version: &str| needing("dictionary", "Dictionary", version, "");
    put_on(&mut fake, &dictionary("2.0")).unwrap();
    put_on(&mut fake, &needing("words", "Words", "1", "dictionary >= 1.5")).unwrap();
    put_on(&mut fake, &needing("letters", "Letters", "1", "dictionary")).unwrap();
    put_on(&mut fake, &needing("mail", "Mail", "1", "words, letters")).unwrap();
    assert_eq!(told(&mut fake, "dictionary", None), ["Letters", "Words"]);
    assert_eq!(told(&mut fake, "mail", None), [""; 0]);
    assert_eq!(told(&mut fake, "nothing", None), [""; 0]);
    let leaves_without = |fake: &mut Fake, version: &str| {
        let package = dictionary(version);
        check(fake, package.len() as u64, reader(&package)).unwrap().1.leaves_without
    };
    assert_eq!(leaves_without(&mut fake, "3.0"), [""; 0]);
    assert_eq!(leaves_without(&mut fake, "1.5"), [""; 0]);
    assert_eq!(leaves_without(&mut fake, "1.4"), ["Words"]);
    // It is told and not refused.
    put_on(&mut fake, &dictionary("1.4")).unwrap();
    // What cannot be read in the registry says nothing.
    fake.set("system/installed/words/needs", "dictionary >").unwrap();
    fake.set("system/installed/letters/needs", "#3").unwrap();
    assert_eq!(told(&mut fake, "dictionary", None), [""; 0]);
    // The version there can be any text. It comes before or after the one that is needed.
    let words = needing("words", "Words", "1", "dictionary >= 1.5");
    fake.set("system/installed/dictionary/version", "\u{1F4A3} .. >= 9").unwrap();
    assert!(check(&mut fake, words.len() as u64, reader(&words)).is_ok());
    fake.set("system/installed/dictionary/version", "1.4 \u{1F4A3}").unwrap();
    let said = refused(&fake, &words, |refusal| matches!(refusal, Refusal::Needs(_)));
    assert_eq!(said, "something it needs is missing: Dictionary (version 1.5 or later; 1.4 \u{1F4A3} is installed)");
}

/// The user looks at the question, and what the program needs goes meanwhile.
#[test]
fn what_is_needed_is_looked_at_once_more_before_the_installation() {
    let mut fake = Fake::new();
    put_on(&mut fake, &needing("dictionary", "Dictionary", "1", "")).unwrap();
    let words = needing("words", "Words", "1", "dictionary >= 1");
    let (head, plan) = check(&mut fake, words.len() as u64, reader(&words)).unwrap();
    uninstall(&mut fake, "dictionary", None).unwrap();
    let before = fake.state();
    let error = install(&mut fake, &head, &plan, reader(&words), |_, _| {}).unwrap_err();
    assert_eq!(error.to_string(), "Another program was installed or taken off meanwhile. Nothing was changed");
    assert_eq!(fake.state(), before);
}

/// What the old version needed comes back with it, wherever the power goes.
#[test]
fn a_cut_update_keeps_what_the_old_version_needs() {
    let mut before = Fake::new();
    put_on(&mut before, &needing("dictionary", "Dictionary", "1", "")).unwrap();
    let words = needing("words", "Words", "1", "dictionary >= 1, system");
    let (undone, done) = cut_at_every_step(&before, &words);
    assert!(undone > 20 && done >= 2, "{undone} undone, {done} done");
    put_on(&mut before, &words).unwrap();
    for next in ["", "dictionary"] {
        let (undone, done) = cut_at_every_step(&before, &needing("words", "Words", "2", next));
        assert!(undone > 20 && done >= 2, "{undone} undone, {done} done");
    }
    assert!(recover(&mut before).is_ok());
    assert_eq!(installed(&mut before)[1].needs, "dictionary >= 1, system");
}
