use super::*;
use crate::identity::Identity;

fn held(entries: &[(&str, &str)]) -> Vec<(String, Value)> {
    entries.iter().map(|(key, text)| (String::from(*key), Value::from(*text))).collect()
}

fn asks(text: &str) -> Asks {
    Asks::parse(text).unwrap()
}

fn answered(about: &str, may: &str) -> Answered {
    Answered { about: asks(about), may: asks(may) }
}

fn permits(about: &str, may: &str) -> Written<'static> {
    Written { answered: Some(answered(about, may)), rules: None }
}

/// Writes these values where `held` is, as the registry does.
fn write(held: &mut Vec<(String, Value)>, values: &[(String, Value)]) {
    for (key, value) in values {
        match held.iter_mut().find(|(other, _)| other.eq_ignore_ascii_case(key)) {
            Some((_, there)) => there.clone_from(value),
            None => held.push((key.clone(), value.clone())),
        }
    }
}

const SUM: &str = "2c8c9f3e504de5f74d4712b54c058d694e72a4c1d1460e62";
const KEY: &str = "ca6a907de5d792922902cf1b19d45ef227caaacc713f999d";

#[test]
fn every_program_that_something_was_said_about_is_found() {
    let entries = [
        (format!("user/permissions/files/{SUM}/asks"), "files, network"),
        (format!("user/permissions/files/{SUM}/from"), "/Home/knock.app"),
        (format!("user/permissions/files/{SUM}/may"), "network"),
        (format!("user/permissions/files/{SUM}/name"), "Knock"),
        (format!("system/permissions/makers/{KEY}/clock/asks"), "network"),
        (format!("system/permissions/makers/{KEY}/clock/may"), "none"),
        (format!("system/permissions/makers/{KEY}/clock/name"), "Clock"),
        (format!("User/Permissions/Makers/{KEY}/Clock/may"), "network"),
        (format!("User/Permissions/Makers/{KEY}/Clock/asks"), "network"),
        // Nothing was said about this one, for `may` is not there.
        (format!("user/permissions/files/{KEY}/asks"), "files"),
        // And these are no records.
        (format!("user/permissions/files/{SUM}"), "files"),
        (format!("user/permissions/files/{SUM}/a/b/may"), "files"),
        (format!("user/permissions/makers/{SUM}/may"), "files"),
        (String::from("user/permissions/others/x/may"), "files"),
        (String::from("user/desktop/files/x/may"), "files"),
        (String::from("other/permissions/files/x/may"), "files"),
    ];
    let entries: Vec<(&str, &str)> = entries.iter().map(|(key, text)| (key.as_str(), *text)).collect();
    let found = records(&held(&entries));
    assert_eq!(found.len(), 2, "{found:?}");
    let [clock, knock] = &found[..] else { unreachable!() };
    assert_eq!((clock.name.as_str(), clock.from.as_deref()), ("Clock", None));
    assert_eq!(clock.place, format!("permissions/makers/{KEY}/clock"));
    assert_eq!((clock.own, clock.common), (Some(answered("network", "network")), Some(answered("network", "nothing"))));
    assert_eq!(clock.stand(Word::Network), Stand::NoForAll);
    assert_eq!(clock.stand(Word::Files), Stand::Open);
    assert_eq!((knock.name.as_str(), knock.from.as_deref()), ("Knock", Some("/Home/knock.app")));
    assert_eq!((knock.own, knock.common), (Some(answered("files, network", "network")), None));
    assert_eq!(knock.stand(Word::Network), Stand::Yes);
    assert_eq!(knock.stand(Word::Files), Stand::No);
}

#[test]
fn what_is_shown_is_what_holds() {
    // Whatever the two have said, the page says yes where the program may, and no or that nobody has said
    // anything where it may not.
    let answers = [
        None,
        Some(("network", "network")),
        Some(("network", "nothing")),
        Some(("files", "files")),
        Some(("files", "files-read")),
        // About a part of all files: whoever has said no to that has not said yes to the whole.
        Some(("documents", "documents")),
        Some(("documents, network", "network")),
        Some(("files-read, pictures", "nothing")),
    ];
    let answers = answers.map(|answer| answer.map(|(about, may)| answered(about, may)));
    for own in answers {
        for common in answers {
            let both = match (own, common) {
                (Some(own), Some(common)) => Some(own.and(common)),
                (own, common) => own.or(common),
            };
            let rights = crate::asks::Rights::of_other(Asks::ALL, both);
            for word in crate::asks::WORDS {
                let stand = stand(own, common, word);
                assert_eq!(stand == Stand::Yes, rights.may.has(word), "{own:?} {common:?} {word:?}");
                // The question about all files is about each part of them as well, also about one that was answered.
                let is_asked = rights.unasked.has(word);
                assert!(is_asked || stand != Stand::Open, "{own:?} {common:?} {word:?}");
                let is_in_files = Asks::of(&[Word::Files]).has(word) && word != Word::Files;
                assert!(!is_asked || is_in_files || stand == Stand::Open, "{own:?} {common:?} {word:?}");
                // What nobody but an administrator can change is what stays a no when the user says yes.
                let after = own.unwrap_or_default().with(word, true);
                let may_then = common.map_or(after, |common| after.and(common)).may.has(word);
                assert_eq!(stand == Stand::NoForAll, !may_then && stand != Stand::Open, "{own:?} {common:?} {word:?}");
            }
        }
    }
}

#[test]
fn a_switch_changes_one_permission_and_nothing_before_it_is_said() {
    let identity = Identity::File([7; 32]);
    let mut record = Record {
        place: identity.place(),
        name: String::from("Knock"),
        from: Some(String::from("/Home/knock.app")),
        id: None,
        own: None,
        common: None,
        own_rules: Rules::default(),
        common_rules: Rules::default(),
    };
    let mut registry = Vec::new();
    let steps = [
        (Word::Network, true, "network", "network"),
        (Word::Files, true, "files, network", "files, network"),
        (Word::Network, false, "files, network", "files"),
        // Without the documents it cannot have all files.
        (Word::Documents, false, "files, network", "files-read, pictures"),
        (Word::Files, true, "files, network", "files"),
        (Word::Files, false, "files, network", "nothing"),
    ];
    for (word, on, about, may) in steps {
        let before = record.own;
        let values = change(Whose::User, &record, word, on);
        // Wherever the writing is cut off, the program may not do more than before and after.
        let most = before.map_or(Asks::NONE, |before| before.may).with(asks(may));
        for count in 0..=values.len() {
            let mut cut = registry.clone();
            write(&mut cut, &values[..count]);
            let read = |key: &str| cut.iter().find(|(other, _)| other == key).and_then(|(_, value)| value.as_text()).map(String::from);
            let may = identity.said_by(Whose::User, read).map_or(Asks::NONE, |said| said.may);
            assert_eq!(may.beyond(most), Asks::NONE, "{word:?} {on} {count}");
        }
        write(&mut registry, &values);
        let now = records(&registry);
        assert_eq!(now.len(), 1);
        assert_eq!(now[0].own, Some(answered(about, may)), "{word:?} {on}");
        assert_eq!((now[0].name.as_str(), now[0].from.as_deref()), ("Knock", Some("/Home/knock.app")));
        record = now[0].clone();
    }
    // Everything taken back: whatever is there goes, and with the first key already nothing is said.
    let keys = keys_of(Whose::User, &record.place);
    registry.retain(|(key, _)| *key != keys[0]);
    assert!(records(&registry).is_empty());
    registry.retain(|(key, _)| !keys.contains(key));
    assert!(registry.is_empty());
}

#[test]
fn installing_is_agreeing_to_what_is_new() {
    // A new program: all of it.
    let agreed = Agreed::to(asks("network, documents"), None);
    assert_eq!((agreed.new, agreed.answered), (asks("network, documents"), answered("network, documents", "network, documents")));
    assert!(agreed.is_something());
    // The same version again, or the next one that asks for the same: the user is not asked, and what was said stays.
    let said = answered("network, documents", "network");
    let agreed = Agreed::to(asks("network, documents"), Some((asks("network, documents"), Some(said))));
    assert_eq!((agreed.new, agreed.answered), (Asks::NONE, said));
    // One permission more. The no from before stays a no.
    let agreed = Agreed::to(asks("network, documents, camera"), Some((asks("network, documents"), Some(said))));
    assert_eq!(agreed.new, asks("camera"));
    assert_eq!(agreed.answered, answered("network, documents, camera", "network, camera"));
    // All files where it had the documents: that is more.
    assert_eq!(Agreed::to(asks("files"), Some((asks("documents"), None))).new, asks("files"));
    // And the documents where it had all files are not.
    assert!(Agreed::to(asks("documents"), Some((asks("files"), None))).new.is_empty());
    // Installed before anybody was asked at that: what is not new the user is asked when the program needs it.
    let agreed = Agreed::to(asks("network, camera"), Some((asks("network"), None)));
    assert_eq!((agreed.new, agreed.answered), (asks("camera"), answered("camera", "camera")));
    assert!(!Agreed::to(asks("network"), Some((asks("network"), None))).is_something());
    assert!(!Agreed::to(Asks::NONE, None).is_something());
}

/// What was written down about a program in this file before an id was.
fn known(file: &str) -> Option<Unsigned<'_>> {
    Some(Unsigned { file, id: "" })
}

#[test]
fn what_was_said_about_the_file_before_goes_when_another_one_is_there() {
    let file = "/Apps/Knock/knock.app";
    let [before, now, other] = [1, 2, 3].map(|sum| Identity::File([sum; 32]).place());
    let mut registry = Vec::new();
    let agreed = Agreed::to(asks("network"), None);
    write(&mut registry, &agreed.values(&before, "Knock", known(file)));
    write(&mut registry, &agreed.values(&other, "Other", known("/Apps/Other/other.app")));
    write(&mut registry, &agreed.values(&now, "Knock", known(file)));
    // What a user has said himself is his own, and goes on in another way.
    write(&mut registry, &held(&[("user/permissions/files/0000/may", "none"), ("user/permissions/files/0000/from", file)]));
    let gone = gone_with(&[file], &now, &registry);
    assert_eq!(gone, keys_of(Whose::Computer, &before));
    assert!(gone_with(&["/Apps/Nobody/nobody.app"], &now, &registry).is_empty());
    // The new version has another name, so it lies elsewhere.
    let file_now = "/Apps/Knock Knock/knock.app";
    write(&mut registry, &agreed.values(&now, "Knock Knock", known(file_now)));
    assert_eq!(gone_with(&[file_now, file], &now, &registry), keys_of(Whose::Computer, &before));
}

#[test]
fn what_the_user_has_said_holds_for_the_version_that_is_installed_over_it() {
    let file = "/Apps/Knock/knock.app";
    let place = |sum: u8| Identity::File([sum; 32]).place();
    let own = |place: &str, about: &str, may: &str, from: &str| {
        values_at(Whose::User, place, permits(about, may), "Knock", known(from))
    };
    let mut registry = Vec::new();
    // An administrator has agreed to all of it, for everybody. This user has said no to a part since.
    write(&mut registry, &Agreed::to(asks("network, camera"), None).values(&place(1), "Knock", known(file)));
    write(&mut registry, &own(&place(1), "network", "nothing", file));
    write(&mut registry, &own(&place(3), "network", "nothing", "/Home/other.app"));
    // The next version, known by its file as well, and one that is known by who has signed it.
    let signed = Identity::Signed { id: String::from("knock"), key: [9; 32] }.place();
    for (now, from) in [(place(2), Some(file)), (signed, None)] {
        let mut registry = registry.clone();
        write(&mut registry, &Agreed::to(asks("network, camera"), None).values(&now, "Knock", from.and_then(known)));
        let Changes { values, gone } = taken_over(&[file], "knock", &now, from, &registry).unwrap();
        write(&mut registry, &values);
        registry.retain(|(key, _)| !gone.contains(key));
        let all = records(&registry);
        let find = |place: &str| all.iter().find(|record| record.place == place);
        let record = find(&now).unwrap();
        assert_eq!((record.stand(Word::Network), record.stand(Word::Camera)), (Stand::No, Stand::Yes));
        assert_eq!(record.from.as_deref(), from);
        // Of the one before what was said for everybody is left, which the Installer removes; of any other all.
        assert_eq!((find(&place(1)).unwrap().own, find(&place(3)).unwrap().own), (None, Some(answered("network", "nothing"))));
        // Once is enough.
        assert_eq!(taken_over(&[file], "knock", &now, from, &registry), None);
    }
    // Settings can have written it down, which knows neither the file nor the id of one that nobody was asked about.
    let mut by_settings = Vec::new();
    write(&mut by_settings, &change_rules(Whose::User, &Record::of(&place(2)), &rules(&["block internet"]), None).values);
    let Changes { values, gone } = taken_over(&[file], "knock", &place(2), Some(file), &by_settings).unwrap();
    assert_eq!((values.len(), gone.len()), (2, 0));
    write(&mut by_settings, &values);
    let record = &records(&by_settings)[0];
    assert_eq!((record.from.as_deref(), record.id.as_deref()), (Some(file), Some("knock")));
    assert_eq!(taken_over(&[file], "knock", &place(2), Some(file), &by_settings), None);
    // Where the user has said something about the new one itself, that holds. And where nothing was said, nothing is.
    let itself = Unsigned { file: "/tmp/knock.app", id: "knock" };
    write(&mut registry, &values_at(Whose::User, &place(2), permits("network", "network"), "Knock", Some(itself)));
    assert_eq!(taken_over(&[file], "knock", &place(2), Some(file), &registry), None);
    assert_eq!(taken_over(&["/Apps/Nobody/nobody.app"], "nobody", &place(4), Some(file), &registry), None);
    // Two records about one place, which the kernel does not leave behind: a no in one of them is a no.
    write(&mut registry, &own(&place(5), "network, camera", "network, camera", file));
    let Changes { values, gone } = taken_over(&[file], "knock", &place(4), Some(file), &registry).unwrap();
    assert!(values.contains(&(format!("user/{}/may", place(4)), Value::from("camera"))), "{values:?}");
    // With them goes the one that had this id and was in no such place: there he has refused nothing.
    assert_eq!(gone.len(), 18);
}

/// The next version may be in another folder, or be called something else. Whoever comes later than the one who has
/// installed it knows it by its id.
#[test]
fn a_no_is_found_again_in_another_folder() {
    let place = |sum: u8| Identity::File([sum; 32]).place();
    let own = |place: &str, about: &str, may: &str, file: &str, id: &str| {
        values_at(Whose::User, place, permits(about, may), "Knock", Some(Unsigned { file, id }))
    };
    let (before, now) = ("/Apps/Knock/knock.app", "/Apps/Knock Knock/knocker.app");
    let mut registry = Vec::new();
    write(&mut registry, &own(&place(1), "network, camera, documents", "camera", before, "knock"));
    write(&mut registry, &own(&place(2), "network", "none", "/Apps/Other/other.app", "other"));
    write(&mut registry, &own(&place(3), "network", "none", before, ""));
    let Changes { values, gone } = taken_over(&[now], "Knock", &place(4), Some(now), &registry).unwrap();
    // What he has refused, and nothing of what he has allowed: that was about a program that may be of
    // somebody else.
    write(&mut registry, &values);
    registry.retain(|(key, _)| !gone.contains(key));
    let all = records(&registry);
    let find = |sum: u8| all.iter().find(|record| record.place == place(sum));
    let record = find(4).unwrap();
    assert_eq!(record.own, Some(answered("network, documents", "none")));
    assert_eq!((record.from.as_deref(), record.id.as_deref()), (Some(now), Some("Knock")));
    // The one before is no more. The one with another id and one that was never installed are still there.
    assert_eq!((find(1), find(2).is_some(), find(3).is_some()), (None, true, true));
    assert_eq!(taken_over(&[now], "knock", &place(4), Some(now), &registry), None);

    // The version that he has answered about where the one before was: that is the same program, and all of it holds.
    let mut registry = own(&place(1), "network, camera", "camera", before, "knock");
    write(&mut registry, &own(&place(5), "documents, camera", "documents", "/Apps/Knock Old/knock.app", "knock"));
    let Changes { values, gone } = taken_over(&[before], "knock", &place(4), Some(before), &registry).unwrap();
    assert!(values.contains(&(format!("user/{}/may", place(4)), Value::from("none"))), "{values:?}");
    assert!(values.contains(&(format!("user/{}/asks", place(4)), Value::from("network, camera"))), "{values:?}");
    assert_eq!(gone.len(), 12);

    // With nothing but a yes about the one elsewhere he is asked again, and what is of no use any more goes.
    let registry = own(&place(1), "network", "network", before, "knock");
    let taken = taken_over(&[now], "knock", &place(4), Some(now), &registry).unwrap();
    assert_eq!((taken.values, taken.gone.len()), (Vec::new(), 6));
    // A signed one takes the no over too, and needs neither a file nor an id.
    let registry = own(&place(1), "network", "none", before, "knock");
    let signed = Identity::Signed { id: String::from("knock"), key: [9; 32] }.place();
    let Changes { values, .. } = taken_over(&[now], "knock", &signed, None, &registry).unwrap();
    assert_eq!(values.iter().map(|(key, _)| key.rsplit('/').next().unwrap()).collect::<Vec<_>>(), ["asks", "name", "may"]);
}

/// A record from before an id was written down gets it, so that the version after this one finds it.
#[test]
fn a_record_without_an_id_gets_one() {
    let file = "/Apps/Knock/knock.app";
    let place = Identity::File([1; 32]).place();
    let mut registry = values_at(Whose::User, &place, permits("network", "none"), "Knock", known(file));
    let Changes { values, gone } = taken_over(&[file], "knock", &place, Some(file), &registry).unwrap();
    assert_eq!((values.len(), gone.len()), (1, 0));
    write(&mut registry, &values);
    let record = &records(&registry)[0];
    assert_eq!((record.id.as_deref(), record.own), (Some("knock"), Some(answered("network", "none"))));
    assert_eq!(taken_over(&[file], "knock", &place, Some(file), &registry), None);
}

fn rules(lines: &[&str]) -> Rules {
    Rules::read(lines.iter().copied(), |line| panic!("{line}"))
}

fn list(lines: &[&str]) -> Value {
    Value::List(lines.iter().copied().map(String::from).collect())
}

/// One who has said where a program may go has said something about it, though nothing about what else it may.
#[test]
fn rules_alone_are_a_record() {
    let place = Identity::File([7; 32]).place();
    let mut record = Record::of(&place);
    record.name = String::from("Knock");
    record.from = Some(String::from("/Home/knock.app"));
    let mut registry = Vec::new();
    let said = rules(&["allow api.chat.com:443", "block tracker.example"]);
    let Changes { values, gone } = change_rules(Whose::User, &record, &said, None);
    write(&mut registry, &values);
    assert!(gone.is_empty());
    let all = records(&registry);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].own, &all[0].own_rules, all[0].from.as_deref()), (None, &said, Some("/Home/knock.app")));
    assert_eq!((all[0].has_said(Whose::User), all[0].has_said(Whose::Computer)), (true, false));
    assert_eq!(all[0].stand(Word::Network), Stand::Open);
    // An administrator has a list of his own.
    let common = rules(&["block internet"]);
    write(&mut registry, &change_rules(Whose::Computer, &all[0], &common, None).values);
    let both = &records(&registry)[0];
    assert_eq!((both.rules_of(Whose::User), both.rules_of(Whose::Computer)), (&said, &common));
    // The switch of a permission leaves the rules as they are, and the last rule that goes leaves what else was said.
    write(&mut registry, &change(Whose::User, both, Word::Network, true));
    let both = &records(&registry)[0];
    assert_eq!((both.own, &both.own_rules), (Some(answered("network", "network")), &said));
    let Changes { values, gone } = change_rules(Whose::User, both, &Rules::default(), None);
    assert_eq!((values, &gone[..]), (Vec::new(), &[format!("user/{place}/reaches")][..]));
    // A server that is allowed is a yes to the network where nobody has said anything about that, and to nothing else.
    let fresh = Record::of(&place);
    let mut registry_of_another = Vec::new();
    write(&mut registry_of_another, &change_rules(Whose::User, &fresh, &said, Some(Word::Network)).values);
    assert_eq!(records(&registry_of_another)[0].own, Some(answered("network", "network")));
    let refused = Record { own: Some(answered("network", "nothing")), ..fresh };
    let values = change_rules(Whose::User, &refused, &said, Some(Word::Network)).values;
    assert!(values.iter().all(|(key, _)| !key.ends_with("/may")), "{values:?}");
    // Where nothing else was said the whole record goes.
    let Changes { values, gone } = change_rules(Whose::Computer, both, &Rules::default(), None);
    assert_eq!((values, gone), (Vec::new(), Vec::from(keys_of(Whose::Computer, &place))));
}

#[test]
fn a_program_of_the_system_has_its_rules_elsewhere() {
    let said = rules(&["block tracker.example"]);
    let Changes { values, gone } = change_rules_of_the_system(Whose::User, "curl.app", &said);
    assert_eq!((&values[..], gone.len()), (&[(String::from("user/firewall/system/curl.app"), list(&["block tracker.example"]))][..], 0));
    let mut registry = values;
    write(&mut registry, &change_rules_of_the_system(Whose::Computer, "Curl.app", &rules(&["allow internet"])).values);
    write(&mut registry, &change_rules_of_the_system(Whose::Computer, "clock.app", &rules(&["block internet"])).values);
    // It is no program with a record, whatever its rules say.
    assert!(records(&registry).is_empty());
    let all = of_the_system(&registry);
    assert_eq!(all.iter().map(|program| program.file.as_str()).collect::<Vec<_>>(), ["clock.app", "curl.app"]);
    assert_eq!((&all[1].own_rules, all[1].common_rules.lines()), (&said, Vec::from([String::from("allow internet")])));
    let Changes { values, gone } = change_rules_of_the_system(Whose::User, "curl.app", &Rules::default());
    assert_eq!((values.len(), &gone[..]), (0, &["user/firewall/system/curl.app"].map(String::from)[..]));
    assert_eq!(change_rules_of_the_system(Whose::User, "a/", &said), Changes::default());
    // A rule that somebody has typed by hand is a text, and counts as a list of one.
    let typed = [(String::from("user/firewall/system/x.app"), Value::from("block internet"))];
    assert_eq!(of_the_system(&typed)[0].own_rules, rules(&["block internet"]));
    // What is there and is neither, or none with a rule in it, is nothing.
    let nothing = [(String::from("user/firewall/system/x.app"), Value::YesNo(true)), (String::from("user/firewall/system/y.app"), list(&["x"]))];
    assert!(of_the_system(&nothing).is_empty());
}

/// What the maker has written into the note is agreed to with the rest, and what was refused stays refused.
#[test]
fn installing_is_agreeing_to_the_servers_as_well() {
    let reaches = |line: &str| Reaches::parse(line).unwrap();
    let new = || Agreed::to(asks("network"), None);
    let place = Identity::File([1; 32]).place();
    let agreed = new().reaching(&reaches("api.chat.com:443, *.chat.com:443"), &Reaches::default(), &Rules::default());
    assert_eq!(agreed.new_servers.to_string(), "api.chat.com:443, *.chat.com:443");
    let values = agreed.values(&place, "Knock", known("/Apps/Knock/knock.app"));
    assert!(values.contains(&(format!("system/{place}/reaches"), list(&["allow api.chat.com:443", "allow *.chat.com:443"]))), "{values:?}");
    // The next version names one more. An administrator has refused one since, and allowed one that nobody has named.
    let since = rules(&["block api.chat.com:443", "allow *.chat.com:443", "allow other.example"]);
    let next = reaches("api.chat.com:443, *.chat.com:443, files.example");
    let agreed = Agreed::default().reaching(&next, &reaches("api.chat.com:443, *.chat.com:443"), &since);
    assert_eq!(agreed.new_servers.to_string(), "files.example");
    assert_eq!(agreed.rules.lines(), ["block api.chat.com:443", "allow *.chat.com:443", "allow other.example", "allow files.example"]);
    assert!(agreed.is_something());
    // One that names nothing goes on with the rules of the one before it.
    let agreed = Agreed::default().reaching(&Reaches::default(), &Reaches::default(), &since);
    assert_eq!((agreed.new_servers.is_empty(), &agreed.rules, agreed.is_something()), (true, &since, true));
    let written: Vec<_> = agreed.values(&place, "Knock", None).into_iter().map(|(key, _)| key).collect();
    assert_eq!(written, [format!("system/{place}/name"), format!("system/{place}/reaches")]);
    assert!(!Agreed::default().reaching(&Reaches::default(), &Reaches::default(), &Rules::default()).is_something());
}

/// The rules of the user go on to hold for the version that comes, as his answers do.
#[test]
fn rules_go_on_with_the_next_version() {
    let place = |sum: u8| Identity::File([sum; 32]).place();
    let (before, now) = ("/Apps/Knock/knock.app", "/Apps/Knock Knock/knock.app");
    let own = |sum: u8, answered: Option<Answered>, lines: &[&str], file: &str| {
        let rules = rules(lines);
        let written = Written { answered, rules: Some(&rules) };
        values_at(Whose::User, &place(sum), written, "Knock", Some(Unsigned { file, id: "knock" }))
    };
    let said = ["allow api.chat.com:443", "block tracker.example"];
    // In the same place all of them, also where nothing else was said.
    for before_said in [None, Some(answered("network", "network"))] {
        let mut registry = own(1, before_said, &said, before);
        let Changes { values, gone } = taken_over(&[before], "knock", &place(2), Some(before), &registry).unwrap();
        write(&mut registry, &values);
        registry.retain(|(key, _)| !gone.contains(key));
        let all = records(&registry);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].place.clone(), all[0].own, &all[0].own_rules), (place(2), before_said, &rules(&said)));
    }
    // Elsewhere, where it may be the program of somebody else, only what it may not.
    let registry = own(1, Some(answered("network", "network")), &said, before);
    let Changes { values, .. } = taken_over(&[now], "knock", &place(2), Some(now), &registry).unwrap();
    assert!(values.contains(&(format!("user/{}/reaches", place(2)), list(&["block tracker.example"]))), "{values:?}");
    assert!(!values.iter().any(|(key, _)| key.ends_with("/may")), "{values:?}");
    // Both of them: a no in one is a no.
    let mut registry = own(1, None, &["allow a.example", "block b.example"], before);
    write(&mut registry, &own(3, None, &["block a.example", "allow b.example", "allow c.example"], "/Apps/Other/knock.app"));
    let Changes { values, gone } = taken_over(&[before], "knock", &place(2), Some(before), &registry).unwrap();
    assert!(values.contains(&(format!("user/{}/reaches", place(2)), list(&["block b.example", "block a.example"]))), "{values:?}");
    assert_eq!(gone.len(), 12);
    // What was said for everybody goes with the version it was said about.
    let common = rules(&["block internet"]);
    let registry = values_at(Whose::Computer, &place(1), Written { answered: None, rules: Some(&common) }, "Knock", known(before));
    assert_eq!(gone_with(&[before], &place(2), &registry), keys_of(Whose::Computer, &place(1)));
}
