use std::collections::BTreeMap;
use std::format;
use std::string::{String, ToString};
use std::vec::Vec;

use super::*;
use crate::reach::Rule;

const KEY: [u8; 32] = [0xA5; 32];

fn clock(key: [u8; 32]) -> Identity {
    Identity::Signed { id: "clock".into(), key }
}

fn said(about: &str, may: &str) -> Answered {
    Answered { about: Asks::read(about), may: Asks::read(may) }
}

/// What is written when the user has said this about the permissions, and nothing about servers.
fn permits(answered: Answered) -> Written<'static> {
    Written { answered: Some(answered), rules: None }
}

/// A program that was started from this file and never installed.
fn loose(file: &str) -> Unsigned<'_> {
    Unsigned { file, id: "" }
}

fn some_rules() -> Rules {
    Rules::read(["allow api.chat.com:443", "block tracker.example"], |line| panic!("{line}"))
}

fn everything(rules: &Rules) -> Written<'_> {
    Written { answered: Some(said("network", "none")), rules: Some(rules) }
}

/// A registry with what an answer about each of these left in it.
#[derive(Default)]
struct Registry(BTreeMap<String, Value>);

impl Registry {
    fn keep(&mut self, identity: &Identity, answered: Answered, file: &str) {
        self.0.extend(identity.values(permits(answered), "Knock", loose(file)));
    }

    fn answered(&self, identity: &Identity) -> Option<Answered> {
        identity.answered(|key| self.0.get(key).and_then(Value::as_text).map(String::from))
    }

    fn files(&self) -> Vec<(String, Value)> {
        let folder = files_of_user() + "/";
        self.0.iter().filter(|(key, _)| key.starts_with(&folder)).map(|(key, value)| (key.clone(), value.clone())).collect()
    }
}

/// Every key is one the registry takes, for the longest id and whatever is in a sum.
#[test]
fn a_record_has_keys_the_registry_can_have() {
    for round in 0..200 {
        let sum: [u8; 32] = std::array::from_fn(|at| (round * 7 + at * 31) as u8);
        for identity in [Identity::File(sum), Identity::Signed { id: "a-very-long-id-of-32-characters-".into(), key: sum }] {
            for (key, _) in identity.values(everything(&some_rules()), "Knock", Unsigned { file: "/tmp/knock.app", id: "knock" }) {
                assert_eq!(duffos_registry::key::normalize(&key).as_ref(), Ok(&key));
                assert!(duffos_registry::key::place(&key).is_ok_and(|(branch, _)| branch == "user"));
            }
            let common = identity.record(Whose::Computer);
            assert!(common.starts_with("system/permissions/"), "{common}");
        }
    }
    // Where the Installer looks for what it has to remove.
    for (whose, (makers, files)) in [Whose::User, Whose::Computer].into_iter().zip(duffos_pack::install::PERMISSIONS) {
        assert!(clock(KEY).record(whose).starts_with(&format!("{makers}/a5a5")));
        assert!(Identity::File(KEY).record(whose).starts_with(&format!("{files}/a5a5")));
    }
    assert_eq!(FROM, duffos_pack::install::FROM);
    assert!(files_of_user().starts_with("user/") && Identity::File([0; 32]).record(Whose::User).starts_with(&files_of_user()));
}

#[test]
fn an_answer_is_found_again() {
    let mut registry = Registry::default();
    let program = Identity::File([1; 32]);
    assert_eq!(registry.answered(&program), None);
    for (about, may) in [("network", "network"), ("network, files", "none"), ("files", "documents"), ("nothing", "nothing")] {
        registry.keep(&program, said(about, may), "/tmp/knock.app");
        assert_eq!(registry.answered(&program), Some(said(about, may)));
    }
    let record = program.record(Whose::User);
    let values: Vec<&str> = registry.0.keys().map(|key| key.strip_prefix(&record).unwrap()).collect();
    assert_eq!(values, ["/asks", "/from", "/may", "/name"]);
    // One that was installed has its id as well, by which its next version is known, and what holds comes last. Of
    // one that is known by who has signed it neither is of any use.
    let installed = Unsigned { file: "/Apps/Knock/knock.app", id: "knock" };
    let rules = some_rules();
    let names = |identity: &Identity| {
        let values = identity.values(everything(&rules), "Knock", installed);
        values.into_iter().map(|(key, _)| String::from(key.rsplit('/').next().unwrap())).collect::<Vec<_>>()
    };
    assert_eq!(names(&program), ["asks", "name", "from", "id", "reaches", "may"]);
    assert_eq!(names(&clock(KEY)), ["asks", "name", "reaches", "may"]);
    // The word for no is one that is read.
    registry.keep(&program, said("network", "none"), "/tmp/knock.app");
    assert_eq!(registry.0[&format!("{record}/may")], Value::from("none"));
    // Somebody has taken the answer away, and left the rest.
    registry.0.remove(&format!("{record}/may"));
    assert_eq!(registry.answered(&program), None);
    // Or has typed in no more than what it may.
    registry.0.clear();
    registry.0.insert(format!("{record}/may"), "camera, nonsense".into());
    assert_eq!(registry.answered(&program), Some(Answered { about: Asks::ALL, may: Asks::read("camera") }));
}

/// Another byte in the file, another key, another id: it is another program, for which nothing
/// was said.
#[test]
fn what_was_said_of_one_program_is_not_said_of_another() {
    let mut registry = Registry::default();
    let mut sum = [7; 32];
    registry.keep(&Identity::File(sum), said("network", "network"), "/tmp/knock.app");
    registry.keep(&clock(KEY), said("network", "network"), "/Apps/Clock/clock.app");
    for bit in 0..NAME_BYTES * 8 {
        sum = [7; 32];
        sum[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(registry.answered(&Identity::File(sum)), None, "bit {bit}");
        let mut key = KEY;
        key[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(registry.answered(&clock(key)), None, "bit {bit}");
    }
    assert_eq!(registry.answered(&Identity::Signed { id: "clock2".into(), key: KEY }), None);
    // A file whose sum is the key of a maker is no program of his, nor the other way round.
    assert_eq!(registry.answered(&Identity::File(KEY)), None);
    assert_eq!(registry.answered(&Identity::Signed { id: "knock".into(), key: [7; 32] }), None);
    // The next version of a program of the same maker is the same program.
    assert_eq!(registry.answered(&clock(KEY)), Some(said("network", "network")));
}

#[test]
fn what_an_administrator_has_said_holds_for_everybody() {
    let mut registry = Registry::default();
    let clock = clock(KEY);
    let common = clock.record(Whose::Computer);
    registry.0.insert(format!("{common}/may"), "network".into());
    registry.0.insert(format!("{common}/asks"), "network, files".into());
    assert_eq!(registry.answered(&clock), Some(said("network, files", "network")));
    // The user can take away and give no more.
    registry.keep(&clock, said("network, files", "none"), "/Apps/Clock/clock.app");
    assert_eq!(registry.answered(&clock), Some(said("network, files", "none")));
    registry.keep(&clock, said("network, files", "network, files"), "/Apps/Clock/clock.app");
    assert_eq!(registry.answered(&clock), Some(said("network, files", "network")));
    // About what nobody else has said something he has the say.
    registry.keep(&clock, said("camera", "camera"), "/Apps/Clock/clock.app");
    assert_eq!(registry.answered(&clock).unwrap().may.to_string(), "network, camera");
}

/// Whoever builds a program has another file each time. Its earlier ones are forgotten, and
/// nobody else's.
#[test]
fn what_was_in_a_file_before_is_forgotten() {
    let mut registry = Registry::default();
    registry.keep(&Identity::File([200; 32]), said("network", "none"), "/Home/other.app");
    for build in 0..100 {
        let program = Identity::File([build; 32]);
        for key in program.to_forget("/Home/mine.app", &registry.files()) {
            assert!(registry.0.remove(&key).is_some());
        }
        registry.keep(&program, said("network", "network"), "/Home/mine.app");
        assert_eq!(registry.0.len(), 2 * 4);
    }
    assert!(registry.answered(&Identity::File([200; 32])).is_some());
    // Asked again about the same file, nothing is to be forgotten.
    assert_eq!(Identity::File([99; 32]).to_forget("/Home/mine.app", &registry.files()), [""; 0]);
    // An installed program leaves the files alone.
    assert_eq!(clock(KEY).to_forget("/Home/mine.app", &registry.files()), [""; 0]);
}

#[test]
fn there_is_an_end_to_what_is_remembered() {
    let mut registry = Registry::default();
    for number in 0..200u8 {
        let program = Identity::File([number.wrapping_mul(37); 32]);
        let file = format!("/Home/{number}.app");
        for key in program.to_forget(&file, &registry.files()) {
            assert!(registry.0.remove(&key).is_some());
        }
        registry.keep(&program, said("network", "network"), &file);
        assert_eq!(registry.0.len(), 4 * usize::from(number + 1).min(MOST_FILES));
        assert!(registry.answered(&program).is_some());
    }
}

#[test]
fn an_installed_program_is_in_its_folder_and_has_its_id() {
    let program = |id: &str, folder: &str| Installed { id: id.into(), folder: folder.into(), key: Some(KEY) };
    let installed = [program("clock", "/Apps/Clock"), program("paint", "/Apps/Paint")];
    let found = |file: &str, id: &str| installed_as(&installed, file, id).map(|program| program.id.to_string());
    for (file, id, expected) in [
        ("/Apps/Clock/clock.app", "clock", Some("clock")),
        ("/apps/CLOCK/Clock.app", "clock", Some("clock")),
        ("/Apps/Clock/tools/clock.app", "clock", Some("clock")),
        // A helper of another name in the same folder, a copy somewhere else, a folder that only
        // begins like it, and one program in the folder of the other.
        ("/Apps/Clock/helper.app", "clock-helper", None),
        ("/tmp/clock.app", "clock", None),
        ("/Apps/Clock2/clock.app", "clock", None),
        ("/Apps/Clock", "clock", None),
        ("/Apps/Paint/clock.app", "clock", None),
        ("/Volumes/STICK/Apps/Clock/clock.app", "clock", None),
        ("/Apps/Clock/clock.app", "", None),
    ] {
        assert_eq!(found(file, id).as_deref(), expected, "{file} {id}");
    }
}

/// A program says itself what it is called, and lies where somebody has put it. Whatever that is, there is
/// room for the answer: or the user is asked about it at every start.
#[test]
fn no_name_keeps_an_answer_out_of_the_registry() {
    let program = Identity::File([1; 32]);
    let long = "\u{e8} un nome ".repeat(1000);
    for name in [long.as_str(), "", "a bell \u{7}\u{85}, \"quotes\" and \\"] {
        let file = format!("/Home/{name}/x.app");
        let values = program.values(everything(&some_rules()), name, loose(&file));
        for (key, value) in &values {
            assert_eq!(value.check(), Ok(()), "{key}");
        }
        let mut registry = Registry::default();
        registry.0.extend(values);
        assert_eq!(registry.answered(&program), Some(said("network", "none")));
        // It is known again as the file that was here before.
        assert_eq!(Identity::File([2; 32]).to_forget(&file, &registry.files()).len(), 5);
        assert_eq!(Identity::File([2; 32]).to_forget("/Home/other.app", &registry.files()).len(), 0);
    }
}

/// All there can be, each as long as it can be, is a file that the registry still reads, and leaves room for more.
#[test]
fn what_is_remembered_of_all_files_has_room() {
    let long = "\u{e8} un nome ".repeat(1000);
    let mut rules = Rules::default();
    while rules.say(Rule::read(&format!("allow a{}.{}.example:50000/tcp", rules.all().len(), "b".repeat(40))).unwrap()).is_ok() {}
    let written = Written { answered: Some(said("files, network", "none")), rules: Some(&rules) };
    let values = Identity::File([1; 32]).values(written, &long, Unsigned { file: &long, id: &long });
    // A sign that is not a letter can take two in the file. In a rule there is none.
    let bytes = |value: &Value| if value.as_list().is_some() { value.to_string().len() } else { 2 * value.to_string().len() };
    let most: usize = values.iter().map(|(key, value)| key.len() + bytes(value) + 8).sum();
    assert!(most * MOST_FILES < duffos_registry::MAX_FILE_BYTES * 7 / 8, "{most}");
    assert!(values.len() * MOST_FILES <= duffos_registry::MAX_BRANCH_VALUES * 5 / 8, "{}", values.len());
}

/// The user and an administrator have a list each. What is no rule in them is told, and left out.
#[test]
fn the_rules_are_beside_the_answer() {
    let mut registry = Registry::default();
    let clock = clock(KEY);
    let only_rules = Written { answered: None, rules: Some(&some_rules()) };
    registry.0.extend(clock.values(only_rules, "Clock", loose("/Apps/Clock/clock.app")));
    let common = format!("{}/reaches", clock.record(Whose::Computer));
    registry.0.insert(common.clone(), Value::List(Vec::from(["block *.example.com".into(), "blok x.example".into()])));
    let mut unread = Vec::new();
    let mut of = |whose| {
        let list = |key: &str| registry.0.get(key).and_then(Value::as_list).map(Vec::from);
        clock.rules_of(whose, list, |line| unread.push(String::from(line)))
    };
    assert_eq!(of(Whose::User), some_rules());
    assert_eq!(of(Whose::Computer).lines(), ["block *.example.com"]);
    assert_eq!(unread, ["blok x.example"]);
    // Who has said where it may go has not said that it may use the network, nor that it may not.
    assert_eq!(registry.answered(&clock), None);
    // A text is no list.
    registry.0.insert(common, Value::from("allow internet"));
    let list = |key: &str| registry.0.get(key).and_then(Value::as_list).map(Vec::from);
    assert!(clock.rules_of(Whose::Computer, list, |_| {}).is_empty());
}
