//! What somebody has chosen about backups, and what follows from it: which folders, where to,
//! and whether one is due today.
//!
//! The choice stands in the registry ([`duffos_registry::system::BACKUP_TARGET`] and those
//! beside it). The program Backup and the desktop, which starts it when a backup is due, read
//! it here in the same way.
//!
//! # Whose files, and where they go
//!
//! | [`Scope`] | What | The folder of the backups |
//! |---|---|---|
//! | Computer, without accounts | `/Home`, or the folders that were chosen | `DuffOS Backup/<computer>` |
//! | Own, with accounts | the same | `DuffOS Backup/<computer>/Users/<user>` |
//! | Everybody, with accounts | `/Users` | `DuffOS Backup/<computer>` |
//!
//! The guard of the system knows these places by their names: with accounts nobody gets at the
//! backups of somebody else, on whatever file system they are (`duffos-guard`, zone "Other
//! homes"). On the volume that the system runs from, those of a user are in his home folder.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{Timestamp, path};
use duffos_registry::system::{BACKUP_EVERY, BACKUP_FOLDERS, BACKUP_ID, BACKUP_NAME, BACKUP_TARGET, personal};
use duffos_registry::{Value, key};

use crate::keep::seconds;
use crate::store::{FOLDER, folder_name};

/// The home folder of whoever is signed in.
const HOME: &str = "/Home";
/// The home folders of all users, and the folder with the backups of the users.
const HOMES: &str = "/Users";
const USERS: &str = "Users";
/// The folder of the system. Its files come from the installation; what the system keeps in there
/// about the computer and its users is none of a backup.
const SYSTEM: &str = "/System";
/// What is never backed up with a folder that it is in: other volumes, which can be chosen by
/// themselves, and what is only there for a while.
const NEVER: [&str; 3] = [SYSTEM, "/Volumes", "/tmp"];
/// What is not backed up of a home folder: what programs can fetch or make again, and what they
/// have laid down there for a moment.
const PASSING: [&str; 4] = ["AppData/*/cache", "AppData/archive", "AppData/print", "AppData/backup"];

/// What is remembered of the last backup, beside the choice. It is not a choice, so a user
/// does not have it from the computer.
const LAST: &str = "system/backup/last";
const TOLD: &str = "system/backup/told it is missing";

const DAY: i64 = 24 * 60 * 60;

/// Whose files are backed up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Those of a computer that has no accounts.
    Computer,
    /// Those of the user whose folder in `/Users` has this name.
    Own(String),
    /// Those of all users of a computer with accounts. It takes an administrator.
    Everybody,
}

/// How often a backup is made without being asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Every {
    Never,
    #[default]
    Day,
    Week,
    Month,
}

impl Every {
    pub const ALL: [Every; 4] = [Every::Day, Every::Week, Every::Month, Every::Never];

    /// The word for it in the registry.
    pub fn word(self) -> &'static str {
        match self {
            Every::Never => "never",
            Every::Day => "day",
            Every::Week => "week",
            Every::Month => "month",
        }
    }

    /// The days from one to the next.
    fn days(self) -> Option<i64> {
        match self {
            Every::Never => None,
            Every::Day => Some(1),
            Every::Week => Some(7),
            Every::Month => Some(30),
        }
    }
}

/// What is to be done today without being asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Today {
    Nothing,
    BackUp,
    /// One is due, and the disk for it is not there: that is said once.
    SayItIsMissing,
}

/// What somebody has chosen, and what is remembered of the last backup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// The top of the volume for the backups. Without one nothing is backed up.
    pub target: Option<String>,
    pub every: Every,
    /// The folders, if others than the home folder were chosen.
    pub folders: Vec<String>,
    /// What the computer is called among the backups, if that is not its name.
    pub name: Option<String>,
    /// What the backups of this computer are known by.
    pub id: Option<String>,
    /// When the last backup was made.
    pub last: Option<Timestamp>,
    /// Whether it was said that the disk is not there.
    pub is_told: bool,
}

impl Scope {
    /// The key at which something is written for these files; `common` is that for the computer.
    fn own_key(&self, common: &str) -> String {
        match self {
            Scope::Own(_) => common.replacen(key::SYSTEM, key::USER, 1),
            Scope::Computer | Scope::Everybody => common.into(),
        }
    }

    /// Where the backups are on the volume whose top is `target`, on a computer with this name.
    pub fn store(&self, target: &str, name: &str) -> String {
        let computer = path::join(FOLDER, &folder_name(name));
        match self {
            Scope::Own(_) if target == path::ROOT => path::join(HOME, &computer),
            Scope::Own(user) => path::join(target, &format!("{computer}/{USERS}/{user}")),
            Scope::Computer | Scope::Everybody => path::join(target, &computer),
        }
    }

    /// The folders to back up: `chosen` ones, or what is backed up when nobody has chosen.
    pub fn paths(&self, chosen: &[String]) -> Vec<String> {
        let usual = if *self == Scope::Everybody { HOMES } else { HOME };
        let folders: Vec<String> = chosen.iter().filter(|folder| may_be_chosen(folder)).cloned().collect();
        if folders.is_empty() || *self == Scope::Everybody { [usual.into()].into() } else { folders }
    }

    /// What is left out of them ([`crate::What::without`]).
    pub fn without(&self, target: &str) -> Vec<String> {
        let homes: &[&str] = if *self == Scope::Everybody { &["/Users/*"] } else { &[HOME] };
        let of_homes = homes.iter().flat_map(|home| PASSING.iter().chain([&FOLDER]).map(move |inside| path::join(home, inside)));
        let backups = path::join(target, FOLDER);
        NEVER.iter().map(|folder| String::from(*folder)).chain([backups]).chain(of_homes).collect()
    }

    /// The branches of the registry that belong to these files.
    pub fn branches(&self) -> &'static [&'static str] {
        match self {
            Scope::Computer => &[key::SYSTEM, key::TYPES, key::APPS],
            Scope::Own(_) => &[key::USER, key::TYPES, key::APPS],
            Scope::Everybody => &[key::SYSTEM],
        }
    }
}

/// Whether somebody can choose this folder to have it backed up.
pub fn may_be_chosen(folder: &str) -> bool {
    let mut names = path::components(folder);
    names.next().is_none_or(|first| !first.eq_ignore_ascii_case(SYSTEM.trim_start_matches(path::SEPARATOR)))
}

impl Choice {
    /// Reads it out of the values below `system/backup` and `user/backup`.
    pub fn read(entries: &[(String, Value)], scope: &Scope) -> Self {
        let at = |wanted: &str| entries.iter().find(|(key, _)| key::same(key, wanted)).map(|(_, value)| value);
        let own = |common: &str| at(&scope.own_key(common));
        // What the computer says is for each user who has not chosen.
        let chosen = |common: &str| own(common).or_else(|| personal(common).and_then(|_| at(common)));
        let text = |value: Option<&Value>| value.map(text_of).filter(|text| !text.is_empty());
        let every = text(chosen(BACKUP_EVERY));
        Self {
            target: text(chosen(BACKUP_TARGET)).map(|target| path::normalize(path::ROOT, &target)),
            every: every.and_then(|word| Every::ALL.into_iter().find(|every| every.word() == word)).unwrap_or_default(),
            folders: match chosen(BACKUP_FOLDERS) {
                Some(Value::List(folders)) => folders.clone(),
                Some(one) => text(Some(one)).into_iter().collect(),
                None => Vec::new(),
            },
            name: text(chosen(BACKUP_NAME)),
            id: text(chosen(BACKUP_ID)),
            last: text(own(LAST)).and_then(|text| time_of(&text)),
            is_told: own(TOLD).and_then(Value::as_yes_no) == Some(true),
        }
    }

    /// What has to be written so that `self` is read where `before` was: the keys with their
    /// values, and `None` for one that is to go.
    pub fn changes(&self, before: &Self, scope: &Scope) -> Vec<(String, Option<Value>)> {
        let text = |text: &Option<String>| text.as_deref().map(Value::from);
        let values = |choice: &Self| {
            [
                (BACKUP_TARGET, text(&choice.target)),
                (BACKUP_EVERY, Some(Value::from(choice.every.word()))),
                (BACKUP_FOLDERS, (!choice.folders.is_empty()).then(|| Value::List(choice.folders.clone()))),
                (BACKUP_NAME, text(&choice.name)),
                (BACKUP_ID, text(&choice.id)),
                (LAST, choice.last.map(|last| Value::from(clock(last).as_str()))),
                (TOLD, choice.is_told.then_some(Value::YesNo(true))),
            ]
        };
        let changed = values(self).into_iter().zip(values(before)).filter(|(new, old)| new != old);
        changed.map(|((common, value), _)| (scope.own_key(common), value)).collect()
    }

    /// Whether a backup is due. The day counts and not the hour: a computer that is used
    /// each evening has one each evening. A last one that is yet to come was made by a clock
    /// that was wrong, and says nothing.
    pub fn is_due(&self, now: Timestamp) -> bool {
        let Some(days) = self.every.days() else { return false };
        match (self.last.and_then(day), day(now)) {
            (Some(last), Some(today)) => today >= last + days || today < last,
            _ => true,
        }
    }

    /// The day of the next one: how many days from now, with 0 for one that is due.
    pub fn days_to_next(&self, now: Timestamp) -> Option<u32> {
        let days = self.every.days()?;
        let left = if self.is_due(now) { 0 } else { day(self.last?)? + days - day(now)? };
        u32::try_from(left).ok()
    }

    /// What is to be done today without being asked for. `is_there` says whether the disk with
    /// the backups can be used; it is only asked if that matters.
    pub fn today(&self, now: Timestamp, is_there: impl FnOnce() -> bool) -> Today {
        if self.target.is_none() || !self.is_due(now) {
            Today::Nothing
        } else if is_there() {
            Today::BackUp
        } else if self.is_told {
            Today::Nothing
        } else {
            Today::SayItIsMissing
        }
    }
}

/// The text of a value that may have been read as something else: a computer called `2001` is
/// stored without quotes.
fn text_of(value: &Value) -> String {
    match value.as_text() {
        Some(text) => text.into(),
        None => format!("{value}"),
    }
}

fn day(time: Timestamp) -> Option<i64> {
    Some(seconds(time)?.div_euclid(DAY))
}

/// A time as the registry has it: `2026-12-22 14:30:00`.
pub fn clock(time: Timestamp) -> String {
    let Timestamp { year, month, day, hour, minute, second } = time;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

fn time_of(text: &str) -> Option<Timestamp> {
    let mut numbers = text.split(['-', ' ', ':']).map(|number| number.parse::<u16>().ok());
    let year = numbers.next()??;
    let mut small = || u8::try_from(numbers.next()??).ok();
    let time = Timestamp { year, month: small()?, day: small()?, hour: small()?, minute: small()?, second: small()? };
    seconds(time).map(|_| time)
}

/// The file in a folder with backups that says whose they are: two computers can have the same
/// name, and take turns with one disk.
pub struct Identity;

impl Identity {
    /// What it is called.
    pub const FILE: &str = "computer.txt";
    const ID: &str = "id = ";

    /// What stands in it.
    pub fn text(name: &str, id: &str) -> String {
        format!("# Backups of the computer {name}, made by DuffOS. Every other computer asks before it uses them.\n{}{id}\n", Self::ID)
    }

    /// What the backups are known by, if the file is one of these.
    pub fn of(text: &str) -> Option<&str> {
        text.lines().find_map(|line| line.trim().strip_prefix(Self::ID)).map(str::trim).filter(|id| !id.is_empty())
    }

    /// Makes one out of random bytes.
    pub fn from_random(random: [u8; 8]) -> String {
        format!("{:016x}", u64::from_be_bytes(random))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        time_of(text).unwrap()
    }

    fn entries(values: &[(&str, &str)]) -> Vec<(String, Value)> {
        values.iter().map(|(key, value)| ((*key).into(), Value::parse(value).unwrap())).collect()
    }

    fn anna() -> Scope {
        Scope::Own("anna".into())
    }

    #[test]
    fn the_backups_of_a_user_are_in_a_folder_of_his_own() {
        let store = |scope: &Scope, target| scope.store(target, "Study/PC");
        assert_eq!(store(&Scope::Computer, "/Volumes/STICK"), "/Volumes/STICK/DuffOS Backup/Study_PC");
        assert_eq!(store(&Scope::Everybody, "/Volumes/STICK"), "/Volumes/STICK/DuffOS Backup/Study_PC");
        assert_eq!(store(&anna(), "/Volumes/STICK"), "/Volumes/STICK/DuffOS Backup/Study_PC/Users/anna");
        assert_eq!(store(&Scope::Computer, "/"), "/DuffOS Backup/Study_PC");
        assert_eq!(store(&anna(), "/"), "/Home/DuffOS Backup/Study_PC");
    }

    #[test]
    fn the_system_and_what_passes_is_left_out() {
        let none: [String; 0] = [];
        assert_eq!([Scope::Computer.paths(&none), anna().paths(&none)], [["/Home"], ["/Home"]]);
        assert_eq!(Scope::Everybody.paths(&["/Home".into()]), ["/Users"]);
        let chosen = ["/Home/Documents".into(), "/system/Users/2".into(), "/".into(), "/Volumes/DATA".into()];
        assert_eq!(anna().paths(&chosen), ["/Home/Documents", "/", "/Volumes/DATA"]);
        // A backup with nothing in it would look like a good one.
        assert_eq!(anna().paths(&["/System".into()]), ["/Home"]);
        assert!(!may_be_chosen("/System") && may_be_chosen("/Systems") && may_be_chosen("/Home/System"));

        let own = anna().without("/Volumes/STICK");
        for path in ["/System", "/Volumes", "/tmp", "/Volumes/STICK/DuffOS Backup", "/Home/AppData/*/cache", "/Home/DuffOS Backup"] {
            assert!(own.iter().any(|without| without == path), "{path}");
        }
        assert!(Scope::Everybody.without("/").iter().any(|without| without == "/Users/*/AppData/*/cache"));
    }

    #[test]
    fn a_user_has_what_the_computer_says_until_he_chooses() {
        let mut values = entries(&[
            ("system/backup/target", "/Volumes/STICK"),
            ("system/backup/every", "week"),
            ("system/backup/folders", "[/Home/Documents, /Projects]"),
            ("system/backup/last", "2026-12-20 10:00:00"),
            ("system/backup/told it is missing", "yes"),
            ("system/backup/name", "2001"),
        ]);
        let computer = Choice::read(&values, &Scope::Computer);
        assert_eq!(computer.target.as_deref(), Some("/Volumes/STICK"));
        assert_eq!((computer.every, computer.last, computer.is_told), (Every::Week, Some(at("2026-12-20 10:00:00")), true));
        assert_eq!(computer.name.as_deref(), Some("2001"));
        assert_eq!(computer.folders, ["/Home/Documents", "/Projects"]);
        // The last backup of the computer is none of the user.
        assert_eq!(Choice::read(&values, &anna()), Choice { last: None, is_told: false, ..computer.clone() });

        values.extend(entries(&[("user/backup/target", "/Volumes/MINE"), ("user/backup/last", "2026-12-24 09:00:00")]));
        let own = Choice::read(&values, &anna());
        assert_eq!((own.target.as_deref(), own.last), (Some("/Volumes/MINE"), Some(at("2026-12-24 09:00:00"))));
        assert_eq!(Choice::read(&values, &Scope::Everybody), computer);
    }

    #[test]
    fn what_is_not_what_it_should_be_is_as_if_nobody_had_chosen() {
        let values = entries(&[
            ("system/backup/target", "\"\""),
            ("system/backup/every", "always"),
            ("system/backup/last", "2026-02-30 10:00:00"),
            ("system/backup/told it is missing", "7"),
        ]);
        assert_eq!(Choice::read(&values, &Scope::Computer), Choice::default());
    }

    #[test]
    fn only_what_has_changed_is_written() {
        let before = Choice { target: Some("/Volumes/STICK".into()), is_told: true, ..Choice::default() };
        assert_eq!(before.changes(&before, &anna()), []);
        let after = Choice {
            last: Some(at("2026-12-24 09:05:07")),
            folders: ["/Home/Documents".into(), "/a, b".into()].into(),
            is_told: false,
            ..before.clone()
        };
        let changes = after.changes(&before, &anna());
        let keys: Vec<_> = changes.iter().map(|(key, value)| (key.as_str(), value.is_some())).collect();
        assert_eq!(keys, [("user/backup/folders", true), ("user/backup/last", true), ("user/backup/told it is missing", false)]);
        for (common, _) in after.changes(&Choice { every: Every::Never, ..Choice::default() }, &Scope::Computer) {
            assert_eq!(key::normalize(&common).as_deref(), Ok(common.as_str()));
        }

        // What is written is what is read.
        let written: Vec<_> = after.changes(&Choice { every: Every::Never, ..Choice::default() }, &anna());
        let entries: Vec<_> = written.into_iter().map(|(key, value)| (key, Value::parse(&format!("{}", value.unwrap())).unwrap())).collect();
        assert_eq!(Choice::read(&entries, &anna()), after);
    }

    #[test]
    fn a_backup_is_due_by_the_day() {
        let choice = |every, last| Choice { every, last: Some(at(last)), ..Choice::default() };
        let due = |every, last, now| choice(every, last).is_due(at(now));
        assert!(!due(Every::Day, "2026-12-20 23:50:00", "2026-12-20 23:59:59"));
        assert!(due(Every::Day, "2026-12-20 23:50:00", "2026-12-21 08:00:00"));
        assert!(!due(Every::Week, "2026-12-20 08:00:00", "2026-12-26 23:00:00"));
        assert!(due(Every::Week, "2026-12-20 23:00:00", "2026-12-27 01:00:00"));
        assert!(due(Every::Month, "2026-12-20 23:00:00", "2027-01-19 01:00:00"));
        assert!(!due(Every::Never, "2020-12-20 23:00:00", "2027-01-19 01:00:00"));
        // The clock was wrong.
        assert!(due(Every::Month, "2099-12-20 23:00:00", "2027-01-19 01:00:00"));
        assert!(Choice::default().is_due(at("2027-01-19 01:00:00")));

        let days = |every, now| choice(every, "2026-12-20 23:00:00").days_to_next(at(now));
        assert_eq!([days(Every::Week, "2026-12-20 23:01:00"), days(Every::Week, "2026-12-26 08:00:00")], [Some(7), Some(1)]);
        assert_eq!([days(Every::Week, "2027-05-01 08:00:00"), days(Every::Never, "2027-05-01 08:00:00")], [Some(0), None]);
    }

    #[test]
    fn that_the_disk_is_not_there_is_said_once() {
        let now = at("2026-12-24 09:00:00");
        let mut choice = Choice { target: Some("/Volumes/STICK".into()), ..Choice::default() };
        assert_eq!(choice.today(now, || true), Today::BackUp);
        assert_eq!(choice.today(now, || false), Today::SayItIsMissing);
        choice.is_told = true;
        assert_eq!([choice.today(now, || false), choice.today(now, || true)], [Today::Nothing, Today::BackUp]);
        choice.last = Some(now);
        assert_eq!(choice.today(now, || panic!("nobody wants to know")), Today::Nothing);
        assert_eq!(Choice::default().today(now, || panic!("nobody wants to know")), Today::Nothing);
    }

    #[test]
    fn whose_backups_they_are_is_written_beside_them() {
        let id = Identity::from_random([0, 1, 2, 3, 4, 5, 0xfe, 0xff]);
        assert_eq!(id, "000102030405feff");
        assert_eq!(Identity::of(&Identity::text("desk", &id)), Some(id.as_str()));
        assert_eq!([Identity::of(""), Identity::of("id = \n"), Identity::of("notes")], [None; 3]);
    }
}
