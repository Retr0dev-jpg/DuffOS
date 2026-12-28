//! What goes into a backup beside the files: the settings, and which programs are installed.
//! Both are text that a person can read.
//!
//! # Nothing secret goes in
//!
//! Whoever has the disk can read the backup. So there is no key, no password and nothing made
//! from one in it: not the branch `secret` of the registry, not the list of the users with what
//! their passwords are checked by, not the seed of the random numbers. The files are in `/System`,
//! which no backup touches ([`crate::Scope::without`]); the values of the registry go through
//! [`is_kept`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_pack::install::INSTALLED;
use duffos_registry::system::LAST_USER;
use duffos_registry::{Line, Value, clock, first_start, key, programs, split_line, updates};

/// The names of the two in a backup.
pub const SETTINGS: &str = "settings.txt";
pub const PROGRAMS: &str = "programs.txt";

/// Words in a key that say that the value is nobody's business, also where there are several of
/// them (`keys`, `hashes`). No program of DuffOS keeps such a thing outside of the branch
/// `secret`; this is for the ones that are installed.
const SECRET_WORDS: [&str; 13] = [
    "apikey", "credential", "hash", "key", "passcode", "passphrase", "passwd", "password", "pin", "privatekey", "pwd", "secret",
    "token",
];

/// Where the values are that say what backups there are, and that are about this computer as it is
/// now: put back, they would say something that is not so.
///
/// What the user has allowed the programs is among them. A backup is on a disk that others can write
/// to, and nobody should be able to allow a program something there. The programs ask again. The same goes for the
/// firewall: which network is at home, what it does without a rule, and where the programs of the system may go. For the
/// same reason the date of the newest catalogue that was seen is one of them: with an older date, a
/// catalogue from before could be taken for a new one.
const OF_THE_MOMENT: [&str; 17] = [
    INSTALLED,
    programs::BRANCH,
    LAST_USER,
    first_start::KEY,
    clock::HARDWARE,
    clock::AHEAD,
    "system/permissions",
    "user/permissions",
    "system/firewall",
    "user/firewall",
    "system/backup/last",
    "system/backup/told",
    "user/backup/last",
    "user/backup/told",
    updates::LAST_CATALOGUE,
    updates::LAST_CHECK,
    updates::TOLD,
];

/// Whether a word, in whatever letters, is one of [`SECRET_WORDS`].
fn is_secret(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|secret| matches!(word.strip_prefix(secret), Some("" | "s" | "es")))
}

/// The words that a name is made of: `api-key`, `api key` and `apiKey` have the same two.
fn words(name: &str) -> impl Iterator<Item = &str> {
    name.split(|letter: char| !letter.is_ascii_alphanumeric()).flat_map(|part| {
        let mut rest = part;
        core::iter::from_fn(move || {
            let begins = |(at, pair): (usize, &[u8])| (pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase()).then_some(at + 1);
            let end = rest.as_bytes().windows(2).enumerate().find_map(begins).unwrap_or(rest.len());
            let (word, behind) = rest.split_at(end);
            rest = behind;
            (!word.is_empty()).then_some(word)
        })
    })
}

/// Whether the value at a key goes into a backup.
pub fn is_kept(key: &str) -> bool {
    let mut names = key.split(key::SEPARATOR);
    let branch = names.next().unwrap_or_default();
    let is_branch = [key::SYSTEM, key::USER, key::TYPES, key::APPS].iter().any(|kept| key::same(branch, kept));
    is_branch && !names.flat_map(words).any(is_secret) && !OF_THE_MOMENT.iter().any(|folder| key::is_under(&key::lower(key), folder))
}

/// The settings as they go into a backup: a line `key = value` for each, as in the registry.
pub fn settings_text(values: &[(String, Value)]) -> String {
    let mut text = String::from("# The settings when the backup was made. Passwords and keys are not among them.\n");
    for (key, value) in values.iter().filter(|(key, _)| is_kept(key)) {
        text.push_str(&format!("{key} = {value}\n"));
    }
    text
}

/// Reads them back. Somebody can have written into the text what does not belong there: that is
/// left out, like a line that says nothing.
pub fn read_settings(text: &str) -> Vec<(String, Value)> {
    let value = |line| match split_line(line) {
        Line::Value { key, value } => Some((key::normalize(key).ok()?, Value::parse(value).ok()?)),
        _ => None,
    };
    text.lines().filter_map(value).filter(|(key, _)| is_kept(key)).collect()
}

/// What the list of the programs begins with.
const PROGRAMS_HEAD: &str = "# The programs that were installed when the backup was made. They are not in it.";

/// A program that was installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// The name the system knows it by.
    pub id: String,
    /// What it is called, with its version.
    pub title: String,
}

/// The list of the programs as it goes into a backup: `Peek 1.2 (peek)`.
pub fn programs_text(programs: &[Program]) -> String {
    let mut text = format!("{PROGRAMS_HEAD}\n");
    for Program { id, title } in programs {
        text.push_str(&format!("{} ({id})\n", title.replace(char::is_control, " ")));
    }
    text
}

/// Reads it back.
pub fn read_programs(text: &str) -> Vec<Program> {
    let program = |line: &str| {
        let (title, id) = line.trim().strip_suffix(')')?.rsplit_once(" (")?;
        Some(Program { id: id.into(), title: title.into() })
    };
    // The first line says what the text is. Another one can begin with the same sign: a program may be called so.
    text.lines().skip_while(|line| *line == PROGRAMS_HEAD).filter_map(program).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_secret_goes_in() {
        for kept in [
            "system/network/address",
            "System/Display/screen size",
            "user/desktop/colour",
            "types/txt",
            "apps/clock/alarms",
            // Whole words count.
            "user/keyboard/layout",
            "apps/mail/keyboard",
            "apps/mail/keyboardLayout",
            "apps/maze/spinning",
            "system/backup/target",
            updates::SOURCE,
        ] {
            assert!(is_kept(kept), "{kept}");
        }
        for secret in [
            "secret/bluetooth/key",
            "Secret/anything",
            "user/mail/Password",
            "apps/mail/server password",
            "apps/mail/api-key",
            "apps/keys/one",
            "apps/bank/pin",
            "apps/bank/pins",
            "apps/sync/hashes",
            "apps/sync/accessToken",
            "apps/sync/apikey",
            "system/wifi/home/passphrase",
            "nonsense/colour",
        ] {
            assert!(!is_kept(secret), "{secret}");
        }
        for of_the_moment in [
            "system/programs/peek",
            "system/installed/peek/version",
            LAST_USER,
            "user/backup/last",
            "system/Backup/Last",
            first_start::KEY,
            clock::AHEAD,
            "user/Permissions/files/1/may",
            "system/permissions/files/1/reaches",
            "system/firewall/mode",
            "system/firewall/networks/52-55-0a-00-02-02 10.0.2.0-24",
            "user/firewall/system/curl.app",
            "apps/update/Last Catalogue",
            updates::TOLD,
        ] {
            assert!(!is_kept(of_the_moment), "{of_the_moment}");
        }
    }

    #[test]
    fn the_settings_come_back_as_they_were() {
        let values: Vec<(String, Value)> = [
            ("user/desktop/colour", Value::from("Sand")),
            ("system/desktop/icons", Value::YesNo(false)),
            ("apps/calc/history", Value::List(["1 + 1 = 2".into(), "a, \"b\"".into()].into())),
            ("apps/player/volume", Value::Number(70)),
            ("apps/mail/name", Value::from("2001")),
        ]
        .map(|(key, value)| (key.into(), value))
        .into();
        let mut all = values.clone();
        all.push(("secret/bluetooth/key".into(), Value::from("0123")));
        let text = settings_text(&all);
        assert!(!text.contains("0123") && !text.contains("bluetooth"), "{text}");
        assert_eq!(read_settings(&text), values);
        // What somebody has written into the text by hand.
        assert_eq!(read_settings("secret/a = 1\nnonsense\nuser//b = 2\nsystem/programs/x = /evil.app\nuser/c = 3\n"), [("user/c".into(), Value::Number(3))]);
    }

    #[test]
    fn the_list_of_the_programs_comes_back() {
        let programs = [("peek", "Peek 1.2"), ("first", "#1 of all 1.0"), ("maze", "Maze (old) 0.1")].map(|(id, title)| Program { id: id.into(), title: title.into() });
        let text = programs_text(&programs);
        assert_eq!(text.lines().last(), Some("Maze (old) 0.1 (maze)"));
        assert_eq!(read_programs(&text), programs);
        assert_eq!(read_programs(""), []);
    }
}
