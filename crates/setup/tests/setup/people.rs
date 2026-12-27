//! What goes along from a computer with accounts: the things of the one who installs, or those
//! of everybody.

use std::collections::BTreeMap;

use duffos_fs::{Access, FsError, Metadata};
use duffos_guard::view::View;
use duffos_setup::{AllUsers, OneUser, People, Source, survey};

use super::disk::Recorder;
use super::systems::*;

/// A computer that Anna, who is signed in, and Bruno use. The files are those on its disk.
struct WithAccounts {
    disk: Medium,
    view: View,
}

const LAST: &str = "first start = pending\nlanguage = de\nnetwork/time zone = Rome\nsecurity/last user = 1\nupdate/last check = 5\n# End of the branch.\n";

impl WithAccounts {
    fn new() -> Self {
        let mut disk = Medium::new(VERSION);
        disk.empty.clear();
        disk.files.retain(|path, _| !["/Home", "/System/Users", "/System/Recycle", "/System/Registry"].iter().any(|of| path.starts_with(of)));
        for (path, contents) in [
            ("/System/Registry/system.txt", LAST),
            ("/System/Registry/secret.txt", "wireless/Quark = strange\n# End of the branch.\n"),
            ("/System/Registry/secret.new", "wireless/Quark = stran"),
            ("/System/Users/users.txt", "the sum of a password"),
            ("/System/Users/users.old", "the sum of a password"),
            ("/System/Users/1/Registry/user.txt", "keyboard/layout = it\nlanguage = it\npermissions/files/1/may = none\n# End of the branch.\n"),
            ("/System/Users/1/Registry/types.txt", "txt = notepad\n# End of the branch.\n"),
            ("/System/Users/1/Registry/apps/notepad.txt", "wrap = yes\n# End of the branch.\n"),
            ("/System/Users/1/Recycle/1.txt", "thrown away"),
            ("/System/Users/2/Registry/user.txt", "language = fr\n# End of the branch.\n"),
            ("/System/Users/2/Recycle/1.txt", "thrown away too"),
            ("/Users/anna/letter.txt", "by Anna"),
            ("/Users/anna/Desktop/Notepad.link", "DuffOS shortcut 1\n"),
            ("/Users/bruno/diary.txt", "by Bruno"),
        ] {
            disk.files.insert(path.into(), contents.into());
        }
        Self { disk, view: View::of_user(1, "anna") }
    }
}

/// What a program of the system gets to see that Anna has started, and that an administrator has
/// allowed to see everything.
impl Source for WithAccounts {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        let mut entries = self.disk.list(&self.view.to_disk(folder))?;
        self.view.show_in(folder, &mut entries);
        Ok(entries)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        self.disk.read(&self.view.to_disk(path), at, into)
    }

    fn access(&mut self, path: &str) -> Option<Access> {
        self.disk.access(&self.view.to_disk(path))
    }
}

/// Installs beside Windows, and says what the plan promised and which files there are then.
fn installed(source: &mut dyn Source, along: bool) -> (String, BTreeMap<String, String>) {
    let before = windows(64, 40, 512);
    let load = survey(source, VERSION, along).unwrap();
    let plan = beside(&look_at(&before), &load);
    let mut disk = Recorder::new(before);
    let done = install_on(&mut disk, &plan, source, &mut Firmware::with_windows()).unwrap();
    assert_eq!(done.files, load.files);
    let files = files_on(&disk.contents, 5);
    let files = files.into_iter().map(|(path, contents)| (path, String::from_utf8_lossy(&contents).into_owned())).collect();
    (all_english(&plan.in_words()), files)
}

/// The values in the text of a branch, without the remarks.
fn values(text: &str) -> Vec<&str> {
    text.lines().filter(|line| !line.is_empty() && !line.starts_with('#')).collect()
}

/// The things of people that a new system has, but for the registry of the computer.
fn personal(files: &BTreeMap<String, String>) -> Vec<&str> {
    let is_personal = |path: &&str| ["/home", "/users", "/system/users", "/system/registry"].iter().any(|of| path.starts_with(of));
    files.keys().map(String::as_str).filter(is_personal).filter(|path| *path != "/system/registry/system.txt").collect()
}

#[test]
fn the_one_who_installs_takes_what_is_his_along() {
    let mut computer = WithAccounts::new();
    let mut source = OneUser::new(&mut computer, "/System/Users/1/Registry".into());
    assert_eq!(source.people(), People::One);
    let (plan, files) = installed(&mut source, true);
    assert!(plan.contains("Your files, your programs and your settings are taken along.\n"), "{plan}");
    assert!(plan.contains("The accounts are not taken along: the new DuffOS asks at its first start who uses it.\n"), "{plan}");
    // His files are where a system without accounts has them, and nothing else is there of
    // anybody: no list with passwords, no key, nothing that was thrown away.
    assert_eq!(
        personal(&files),
        [
            "/home/desktop/notepad.link",
            "/home/letter.txt",
            "/system/registry/apps/notepad.txt",
            "/system/registry/types.txt",
            "/system/registry/user.txt",
        ]
    );
    assert_eq!(files["/home/letter.txt"], "by Anna");
    assert_eq!(files["/system/registry/apps/notepad.txt"], "wrap = yes\n# End of the branch.\n");
    // What he had set for himself is what holds for the computer now, and he is asked only who
    // uses it.
    let system = &files["/system/registry/system.txt"];
    // Windows, which is on this disk, keeps the clock of the computer in local time.
    let wanted =
        ["clock/hardware = local", "first start = user", "keyboard/layout = it", "language = it", "network/time zone = Rome", "update/last check = 5"];
    assert_eq!(values(system), wanted);
    assert_eq!(values(&files["/system/registry/user.txt"]), ["permissions/files/1/may = none"]);
}

#[test]
fn on_the_new_system_his_files_are_those_of_the_first_user() {
    let mut computer = WithAccounts::new();
    computer.view = View::of_user(2, "bruno");
    let owner = |source: &mut dyn Source, path: &str| source.access(path).map(|access| (access.owner, access.mode));
    assert_eq!(owner(&mut computer, "/Home/diary.txt"), Some((2, 3)));
    let mut one = OneUser::new(&mut computer, "/System/Users/2/Registry".into());
    assert_eq!(owner(&mut one, "/Home/diary.txt"), Some((1, 3)));
    assert_eq!(owner(&mut one, "/System/Apps/notepad.app"), Some((0, 7)));
    // Where the accounts go along the numbers mean the same people.
    assert_eq!(owner(&mut AllUsers::new(&mut computer), "/Home/diary.txt"), Some((2, 3)));
}

#[test]
fn a_new_beginning_speaks_the_language_of_the_one_who_installs() {
    let mut computer = WithAccounts::new();
    let mut source = OneUser::new(&mut computer, "/System/Users/1/Registry".into());
    let (plan, files) = installed(&mut source, false);
    assert!(plan.contains("The new DuffOS begins without your files and settings."), "{plan}");
    assert!(!plan.contains("The accounts"), "{plan}");
    assert_eq!(personal(&files), [""; 0]);
    let system = &files["/system/registry/system.txt"];
    let wanted =
        ["clock/hardware = local", "first start = everything", "keyboard/layout = it", "language = it", "network/time zone = Rome"];
    assert_eq!(values(system), wanted);
}

#[test]
fn everybody_can_be_taken_along() {
    let mut computer = WithAccounts::new();
    let mut source = AllUsers::new(&mut computer);
    let (plan, files) = installed(&mut source, true);
    let words = "The files and settings of all users are taken along, and they sign in with their passwords as before.\n";
    assert!(plan.contains(words), "{plan}");
    assert!(!plan.contains("The accounts are not"), "{plan}");
    assert_eq!(
        personal(&files),
        [
            "/system/users/1/registry/apps/notepad.txt",
            "/system/users/1/registry/types.txt",
            "/system/users/1/registry/user.txt",
            "/system/users/2/registry/user.txt",
            "/system/users/users.old",
            "/system/users/users.txt",
            "/users/anna/desktop/notepad.link",
            "/users/anna/letter.txt",
            "/users/bruno/diary.txt",
        ]
    );
    assert_eq!(files["/system/users/users.txt"], "the sum of a password");
    // Nobody is asked anything: the system goes on as it is, without the word of an old Install
    // DuffOS.
    assert_eq!(values(&files["/system/registry/system.txt"])[1..], values(LAST)[1..]);
}

#[test]
fn two_computers_do_not_take_the_same_backups_for_their_own() {
    let own = "backup/every = day\nbackup/id = 0011223344556677\nbackup/target = /Volumes/STICK\nlanguage = fr\n# End of the branch.\n";
    let of_all = "backup/id = 8899aabbccddeeff\nbackup/name = desk\nlanguage = de\n# End of the branch.\n";
    let computer = || {
        let mut computer = WithAccounts::new();
        computer.disk.files.insert("/System/Users/2/Registry/user.txt".into(), own.into());
        computer.disk.files.insert("/System/Registry/system.txt".into(), of_all.into());
        computer
    };
    // What was chosen goes along, and by what they are known does not: the new system asks.
    let (mut everybody, mut bruno, mut nobody) = (computer(), computer(), computer());
    bruno.view = View::of_user(2, "bruno");
    let (_, files) = installed(&mut AllUsers::new(&mut everybody), true);
    assert_eq!(values(&files["/system/users/2/registry/user.txt"]), ["backup/every = day", "backup/target = /Volumes/STICK", "language = fr"]);
    assert!(files["/system/users/1/registry/user.txt"].starts_with("keyboard/layout = it\n"));
    let system = |files: &BTreeMap<String, String>| files["/system/registry/system.txt"].clone();
    assert!(values(&system(&files)).starts_with(&["backup/name = desk"]), "{}", system(&files));
    let (_, files) = installed(&mut OneUser::new(&mut bruno, "/System/Users/2/Registry".into()), true);
    let chosen = ["backup/every = day", "backup/name = desk", "backup/target = /Volumes/STICK"];
    assert!(values(&system(&files)).starts_with(&chosen), "{}", system(&files));
    // Without accounts.
    let (_, files) = installed(&mut nobody.disk, true);
    assert!(values(&system(&files)).starts_with(&["backup/name = desk"]), "{}", system(&files));
}

#[test]
fn what_was_put_off_is_still_asked() {
    let mut computer = WithAccounts::new();
    computer.disk.files.insert("/System/Registry/system.txt".into(), b"first start = everything\n# End of the branch.\n".to_vec());
    let mut source = OneUser::new(&mut computer, "/System/Users/1/Registry".into());
    let (_, files) = installed(&mut source, true);
    assert!(values(&files["/system/registry/system.txt"]).contains(&"first start = everything"));
}

#[test]
fn who_has_never_set_anything_has_nothing_to_take_along() {
    let mut computer = WithAccounts::new();
    computer.disk.files.retain(|path, _| !path.starts_with("/System/Users/1/Registry"));
    let mut source = OneUser::new(&mut computer, "/System/Users/1/Registry".into());
    let names = |entries: Vec<Metadata>| entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>();
    assert_eq!(names(source.list("/System/Registry").unwrap()), ["secret.new", "secret.txt", "system.txt"]);
    assert_eq!(source.read("/System/Registry/user.txt", 0, &mut [0; 8]), Err(FsError::NotFound));
    let (_, files) = installed(&mut source, true);
    assert_eq!(personal(&files), ["/home/desktop/notepad.link", "/home/letter.txt", "/system/registry/user.txt"]);
}
