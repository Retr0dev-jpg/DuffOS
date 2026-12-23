use std::collections::BTreeMap;
use std::vec;

use super::*;
use crate::testing::{self, Chance, TestVolume, after_power_cut, everything, put};
use crate::users::Password;

/// What is on a computer that nobody has an account on. Each file says where it
/// was made.
const WITHOUT: [&str; 11] = [
    "/Home/notes.txt",
    "/Home/Desktop/a.txt",
    "/Home/Documents/letter.txt",
    "/Home/empty/",
    "/System/Recycle/old.txt",
    "/System/Registry/system.txt",
    "/System/Registry/types.txt",
    "/System/Registry/apps/clock.txt",
    "/System/random seed",
    "/docs/index.txt",
    "/readme.txt",
];

fn volume(files: &[&str]) -> TestVolume {
    let mut volume = testing::volume();
    for file in files {
        put(&mut volume, file);
    }
    volume
}

fn new(name: &str) -> New {
    New { name: name.into(), kind: Kind::Standard, picture: 0, password: Password::Hash("$a$b".into()) }
}

/// A volume that carries out a number of changes. Then the power goes, or, with
/// `once`, one change fails and those after it do not.
struct Cut {
    volume: TestVolume,
    left: usize,
    once: bool,
    /// Files whose contents are in the cache of the disk only.
    cached: Vec<String>,
    /// The volume does not find its way to the folder of the list.
    lost: bool,
}

impl Cut {
    fn after(volume: TestVolume, left: usize) -> Self {
        Self { volume, left, once: false, cached: Vec::new(), lost: false }
    }

    fn step(&mut self) -> Result<(), FsError> {
        if self.left == 0 {
            if self.once {
                self.left = usize::MAX;
            }
            return Err(FsError::NoSpace);
        }
        self.left -= 1;
        Ok(())
    }

    /// The volume after the power went: what was not synced is zeros.
    fn off(mut self) -> TestVolume {
        for path in core::mem::take(&mut self.cached) {
            let size = FileSystem::metadata(&mut self.volume, &path).unwrap().size;
            self.volume.overwrite(&path, 0, &vec![0; size as usize]).unwrap();
        }
        self.volume
    }
}

impl Volume for Cut {
    fn list(&mut self, path: &str) -> Result<Vec<Metadata>, FsError> {
        FileSystem::list(&mut self.volume, path)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
        if self.lost && path.starts_with("/System/Users/") {
            return Err(FsError::Corrupt("a test"));
        }
        FileSystem::metadata(&mut self.volume, path)
    }

    fn read(&mut self, path: &str, buffer: &mut [u8]) -> Result<usize, FsError> {
        Volume::read(&mut self.volume, path, buffer)
    }

    fn write(&mut self, path: &str, data: &[u8]) -> Result<(), FsError> {
        let result = self.step();
        // The power goes in the middle of it.
        let data = if result.is_ok() { data } else { &data[..data.len() / 2] };
        Volume::write(&mut self.volume, path, data)?;
        self.cached.push(path.into());
        result
    }

    fn create_dir(&mut self, path: &str) -> Result<(), FsError> {
        self.step()?;
        FileSystem::create_dir(&mut self.volume, path)
    }

    fn remove(&mut self, path: &str) -> Result<(), FsError> {
        self.step()?;
        self.cached.retain(|cached| cached != path);
        FileSystem::remove(&mut self.volume, path)
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.step()?;
        FileSystem::rename(&mut self.volume, from, to)
    }

    fn replace(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        self.step()?;
        for cached in &mut self.cached {
            if cached == from {
                *cached = to.into();
            }
        }
        FileSystem::replace(&mut self.volume, from, to)
    }

    fn sync(&mut self) -> Result<(), FsError> {
        self.step()?;
        self.cached.clear();
        FileSystem::sync(&mut self.volume)
    }
}

/// What the system does at each start.
fn start(volume: &mut impl Volume) -> Result<Users, FsError> {
    let loaded = load(volume);
    let mut users = loaded.users.unwrap_or_else(|| panic!("nobody gets in: {:?}", loaded.trouble));
    if loaded.save {
        save(volume, &users)?;
    }
    finish(volume, &mut users, |_| {})?;
    Ok(users)
}

/// Everything on the volume but the list of the users.
fn files(volume: &mut TestVolume) -> BTreeMap<String, String> {
    let mut files = everything(volume);
    for file in [FILE, COPY] {
        files.remove(file);
    }
    files
}

/// Where the files of [`WITHOUT`] are, with the change that `to` makes to a
/// path, and what else is there.
fn moved(to: impl Fn(&str) -> String, more: &[&str]) -> BTreeMap<String, String> {
    let text = |path: &str| if path.ends_with('/') { String::new() } else { String::from(path) };
    WITHOUT.iter().map(|path| (to(path), text(path))).chain(more.iter().map(|path| (String::from(*path), text(path)))).collect()
}

fn without_accounts() -> BTreeMap<String, String> {
    moved(|path| String::from(path), &[])
}

/// The files of the computer as those of Anna, the first user.
fn annas(path: &str) -> String {
    path.replace("/Home/", "/Users/anna/")
        .replace("/System/Recycle/", "/System/Users/1/Recycle/")
        .replace("/System/Registry/types.txt", "/System/Users/1/Registry/types.txt")
        .replace("/System/Registry/apps/", "/System/Users/1/Registry/apps/")
}

/// Bruno has an account and three files.
const BRUNOS: [&str; 3] = ["/Users/bruno/his.txt", "/System/Users/2/Recycle/his.txt", "/System/Users/2/Registry/user.txt"];

/// A computer with Anna alone.
fn with_anna() -> TestVolume {
    let mut volume = volume(&WITHOUT);
    let mut users = start(&mut volume).unwrap();
    create(&mut volume, &mut users, new("Anna")).unwrap();
    finish(&mut volume, &mut users, |_| {}).unwrap();
    volume
}

/// A computer with Anna and Bruno.
fn with_both() -> TestVolume {
    let mut volume = with_anna();
    let mut users = start(&mut volume).unwrap();
    create(&mut volume, &mut users, new("Bruno")).unwrap();
    finish(&mut volume, &mut users, |_| {}).unwrap();
    for file in BRUNOS {
        put(&mut volume, file);
    }
    volume
}

fn names(users: &Users) -> Vec<&str> {
    users.iter().map(|user| user.name.as_str()).collect()
}

type Change = fn(&mut Cut, &mut Users) -> Result<(), Failure>;

/// One change to a computer: how it is before, what is done, and who the users
/// are and what is on the volume before and after.
struct Case {
    before: fn() -> TestVolume,
    change: Change,
    first: (&'static [&'static str], BTreeMap<String, String>),
    last: (&'static [&'static str], BTreeMap<String, String>),
}

fn cases() -> Vec<Case> {
    let anna = || moved(annas, &[]);
    let both = || moved(annas, &BRUNOS);
    let kept = || {
        let mut files = anna();
        files.insert("/Users/anna/Documents/Files of Bruno/his.txt".into(), BRUNOS[0].into());
        files
    };
    vec![
        Case {
            before: || volume(&WITHOUT),
            change: |volume, users| create(volume, users, new("Anna")).map(drop),
            first: (&[], without_accounts()),
            last: (&["Anna"], anna()),
        },
        Case {
            before: with_anna,
            change: |volume, users| create(volume, users, new("Bruno")).map(drop),
            first: (&["Anna"], anna()),
            last: (
                &["Anna", "Bruno"],
                moved(annas, &["/Users/bruno/", "/System/Users/2/Recycle/", "/System/Users/2/Registry/"]),
            ),
        },
        Case {
            before: with_both,
            change: |volume, users| change(volume, users, |users| users.leave(2, Files::Delete)),
            first: (&["Anna", "Bruno"], both()),
            last: (&["Anna"], anna()),
        },
        Case {
            before: with_both,
            change: |volume, users| change(volume, users, |users| users.leave(2, Files::KeepFor(1))),
            first: (&["Anna", "Bruno"], both()),
            last: (&["Anna"], kept()),
        },
        Case {
            before: with_anna,
            change: |volume, users| change(volume, users, |users| users.leave(1, Files::Delete)),
            first: (&["Anna"], anna()),
            last: (&[], without_accounts()),
        },
    ]
}

/// Holds a computer that was started again against what it was before the
/// change and after it: it has to be one of the two, with every file. Answers
/// whether it is the second.
fn is_changed(case: &Case, volume: &mut TestVolume, users: &Users, when: &str) -> bool {
    let files = files(volume);
    let found = [&case.first, &case.last].into_iter().position(|(who, _)| names(users) == **who);
    let changed = found.unwrap_or_else(|| panic!("{when}: {users:?}")) == 1;
    let expected = if changed { &case.last.1 } else { &case.first.1 };
    assert_eq!(&files, expected, "{when}");
    // The next start finds nothing more to do, and says the same.
    let mut writes = Cut::after(testing::mount(volume_copy(volume)), 0);
    assert_eq!(start(&mut writes).as_ref(), Ok(users), "{when}");
    changed
}

/// A copy of the disk of a volume that goes on.
fn volume_copy(volume: &mut TestVolume) -> testing::TestDisk {
    let disk = core::mem::replace(volume, testing::volume()).into_device();
    *volume = testing::mount(disk.clone());
    disk
}

/// The power goes after every single step of each change, and then once more
/// after every step of the start that puts it in order.
#[test]
fn a_power_cut_leaves_what_was_or_what_is_to_be() {
    for (number, case) in cases().iter().enumerate() {
        let run = |cut: &mut Cut| {
            let mut users = start(cut)?;
            match (case.change)(cut, &mut users) {
                Ok(()) => finish(cut, &mut users, |_| {}),
                Err(Failure::Volume(error)) => Err(error),
                Err(Failure::User(error)) => panic!("{error:?}"),
            }
        };
        let (mut steps, mut changed) = (0, 0);
        loop {
            let mut cut = Cut::after((case.before)(), steps);
            let is_done = run(&mut cut).is_ok();
            let mut left = after_power_cut(cut.off());
            let disk = volume_copy(&mut left);
            let when = std::format!("case {number}, cut after {steps} steps");
            let users = start(&mut left).unwrap();
            changed += usize::from(is_changed(case, &mut left, &users, &when));
            let mut again = 0;
            loop {
                let mut cut = Cut::after(testing::mount(disk.clone()), again);
                let is_done = start(&mut cut).is_ok();
                let mut left = after_power_cut(cut.off());
                let users_again = start(&mut left).unwrap();
                assert_eq!(names(&users_again), names(&users), "{when} and {again}");
                is_changed(case, &mut left, &users_again, &std::format!("{when} and {again}"));
                if is_done {
                    break;
                }
                again += 1;
            }
            if is_done {
                break;
            }
            steps += 1;
        }
        assert!(steps > 9 && changed > 1 && changed < steps, "case {number}: {changed} of {steps}");
    }
}

/// The same with every write to the disk, so with half a change of a folder
/// too, on the volume the system is on.
#[test]
fn a_power_cut_between_two_sectors_does_no_harm_either() {
    for (number, case) in cases().iter().enumerate() {
        let mut volume = (case.before)();
        let users = start(&mut volume).unwrap();
        FileSystem::sync(&mut volume).unwrap();
        let before = volume.into_device();
        let mut writes = 0;
        loop {
            let mut users = users.clone();
            let mut disk = before.clone();
            disk.writes_left = writes;
            let mut cut = Cut::after(testing::mount(disk), usize::MAX);
            let result = (case.change)(&mut cut, &mut users).and_then(|()| Ok(finish(&mut cut, &mut users, |_| {})?));
            let mut left = after_power_cut(cut.volume);
            let users = start(&mut left).unwrap();
            is_changed(case, &mut left, &users, &std::format!("case {number}, cut after {writes} writes"));
            if result.is_ok() {
                break;
            }
            writes += 1;
        }
        assert!(writes > 30, "{writes}");
    }
}

/// And with a disk that has carried out only some of what it was told since the
/// last flush. On FAT32 that can cost a file, but not the list: it is the one
/// from before or the one from after, and nobody is locked out.
fn lose_what_was_not_flushed(rounds: u64) {
    for (number, case) in cases().iter().enumerate() {
        let mut volume = (case.before)();
        let users = start(&mut volume).unwrap();
        FileSystem::sync(&mut volume).unwrap();
        let before = volume.into_device();
        let mut writes = 0;
        loop {
            let mut users = users.clone();
            let mut disk = before.clone();
            disk.writes_left = writes;
            let mut cut = Cut::after(testing::mount(disk), usize::MAX);
            let result = (case.change)(&mut cut, &mut users).and_then(|()| Ok(finish(&mut cut, &mut users, |_| {})?));
            let left = cut.volume.into_device();
            for round in 0..rounds {
                let mut chance = Chance::new((writes as u64) << 32 | round);
                let mut disk = left.clone();
                disk.lose(|| chance.below(2) == 0);
                disk.writes_left = usize::MAX;
                let mut volume = testing::mount(disk);
                let is_sound = volume.check().unwrap().damage.is_none();
                let when = std::format!("case {number}, {writes} writes, round {round}");
                let loaded = load(&mut volume);
                let users = loaded.users.unwrap_or_else(|| panic!("{when}: {:?}", loaded.trouble));
                let is = |who: &[&str]| names(&users) == who;
                assert!(is(case.first.0) || is(case.last.0), "{when}: {users:?}");
                if is_sound {
                    assert_eq!(names(&start(&mut volume).unwrap()), names(&users), "{when}");
                }
            }
            if result.is_ok() {
                break;
            }
            writes += 1;
        }
    }
}

#[test]
fn what_the_cache_of_a_disk_loses_is_not_the_list() {
    lose_what_was_not_flushed(5);
}

/// The same for longer, about a minute.
#[test]
#[ignore = "takes a minute"]
fn what_the_cache_of_a_disk_loses_is_not_the_list_either() {
    lose_what_was_not_flushed(150);
}

/// A disk that is full, or that fails once: the list in the memory and the one
/// on the disk still say the same, and it can be tried again.
#[test]
fn a_change_that_fails_was_not_made() {
    for (number, case) in cases().iter().enumerate() {
        for step in 0.. {
            let mut cut = Cut::after((case.before)(), usize::MAX);
            let mut users = start(&mut cut).unwrap();
            let before = users.clone();
            (cut.left, cut.once) = (step, true);
            let result = (case.change)(&mut cut, &mut users);
            if result.is_ok() {
                assert!(step > 5, "case {number}: {step}");
                break;
            }
            assert_eq!(result, Err(Failure::Volume(FsError::NoSpace)));
            assert_eq!(users, before, "case {number}, step {step}");
            assert_eq!(start(&mut cut).unwrap(), before, "case {number}, step {step}");
            (case.change)(&mut cut, &mut users).unwrap();
            finish(&mut cut, &mut users, |_| {}).unwrap();
            assert!(is_changed(case, &mut cut.volume, &users, "the second try"));
        }
    }
}

#[test]
fn the_log_is_told_what_happened() {
    let mut volume = volume(&WITHOUT);
    let mut users = start(&mut volume).unwrap();
    let mut said = Vec::new();
    create(&mut volume, &mut users, new("Anna")).unwrap();
    finish(&mut volume, &mut users, |did| said.push(did)).unwrap();
    assert_eq!(said, [Did::Moved { name: "Anna".into(), home: "/Users/anna".into() }]);
    assert_eq!(users.moving, None);
    for name in ["Bruno", "Eve"] {
        create(&mut volume, &mut users, new(name)).unwrap();
    }
    said.clear();
    finish(&mut volume, &mut users, |did| said.push(did)).unwrap();
    assert_eq!(said, [], "new users are nothing to tell: whoever made them knows it");
    // Two at once.
    change(&mut volume, &mut users, |users| {
        users.leave(2, Files::KeepFor(1))?;
        users.leave(3, Files::Delete)
    })
    .unwrap();
    finish(&mut volume, &mut users, |did| said.push(did)).unwrap();
    change(&mut volume, &mut users, |users| users.leave(1, Files::Delete)).unwrap();
    finish(&mut volume, &mut users, |did| said.push(did)).unwrap();
    let kept = Some("/Users/anna/Documents/Files of Bruno".into());
    assert_eq!(
        said,
        [
            Did::Removed { name: "Bruno".into(), kept },
            Did::Removed { name: "Eve".into(), kept: None },
            Did::WithoutAccounts { name: "Anna".into(), home: "/Home".into() },
        ]
    );
    let mut expected = without_accounts();
    expected.insert("/Home/Documents/Files of Bruno/".into(), String::new());
    assert_eq!(files(&mut volume), expected);
}

/// What somebody is called need not be the name of a folder, and there may be
/// one already.
#[test]
fn files_that_are_kept_find_a_place() {
    let mut volume = with_anna();
    let mut users = start(&mut volume).unwrap();
    put(&mut volume, "/Users/anna/Documents/Files of Bruno/older.txt");
    for (name, file) in [
        ("Bruno", "/Users/anna/Documents/Files of Bruno 2/x"),
        ("Bruno", "/Users/anna/Documents/Files of Bruno 3/x"),
        ("A/B", "/Users/anna/Documents/Files of ab/x"),
        ("What?", "/Users/anna/Documents/Files of what/x"),
        ("..", "/Users/anna/Documents/Files of user/x"),
        ("Dr.", "/Users/anna/Documents/Files of dr/x"),
    ] {
        let number = create(&mut volume, &mut users, new(name)).unwrap();
        finish(&mut volume, &mut users, |_| {}).unwrap();
        let home = home_of(&users.get(number).unwrap().folder);
        let mine = path::join(&home, "x");
        put(&mut volume, &mine);
        change(&mut volume, &mut users, |users| users.leave(number, Files::KeepFor(1))).unwrap();
        finish(&mut volume, &mut users, |_| {}).unwrap();
        assert_eq!(everything(&mut volume).get(file), Some(&mine), "{name}");
        assert!(FileSystem::metadata(&mut volume, &home).is_err(), "{name}");
    }
}

/// A folder that somebody has made where one is to go to: nothing is put over
/// anything, and nothing is lost.
#[test]
fn what_is_in_the_way_stays() {
    // An empty folder is nothing in the way.
    let mut volume = volume(&WITHOUT);
    put(&mut volume, "/Users/");
    let mut users = start(&mut volume).unwrap();
    assert!(FileSystem::metadata(&mut volume, "/Users").is_ok(), "it is not the system's");
    create(&mut volume, &mut users, new("Anna")).unwrap();
    // One of the name of the user: he gets another.
    finish(&mut volume, &mut users, |_| {}).unwrap();
    assert_eq!(files(&mut volume), moved(annas, &[]));

    // While there are accounts, an administrator makes a folder /Home, and his
    // files come back to where they can.
    put(&mut volume, "/Home/mine.txt");
    change(&mut volume, &mut users, |users| users.leave(1, Files::Delete)).unwrap();
    let mut said = Vec::new();
    finish(&mut volume, &mut users, |did| said.push(did)).unwrap();
    let home = "/Home/Documents/Files of Anna";
    assert_eq!(said, [Did::WithoutAccounts { name: "Anna".into(), home: home.into() }]);
    let mut expected = moved(|path| path.replace("/Home/", "/Home/Documents/Files of Anna/"), &["/Home/mine.txt"]);
    expected.retain(|path, _| !path.contains("empty"));
    expected.insert("/Home/Documents/Files of Anna/empty/".into(), String::new());
    assert_eq!(files(&mut volume), expected);
    assert_eq!(start(&mut volume), Ok(Users { last: 0, ..Users::default() }));
}

/// What is there of somebody who is not in the list any more, as after a list was
/// made again, does not lock the computer when the last user goes.
#[test]
fn nothing_of_a_user_is_left_behind_the_last_one() {
    let mut volume = with_anna();
    put(&mut volume, "/System/Users/9/Registry/user.txt");
    let mut users = start(&mut volume).unwrap();
    change(&mut volume, &mut users, |users| users.leave(1, Files::Delete)).unwrap();
    for steps in 0.. {
        let mut cut = Cut::after(testing::mount(volume_copy(&mut volume)), steps);
        let is_done = start(&mut cut).is_ok();
        let mut left = after_power_cut(cut.off());
        assert_eq!(start(&mut left), Ok(Users::default()), "{steps}");
        assert_eq!(files(&mut left), without_accounts(), "{steps}");
        if is_done {
            break;
        }
    }
}

#[test]
fn a_home_of_the_same_name_is_not_taken_over() {
    let mut volume = volume(&WITHOUT);
    put(&mut volume, "/Users/ANNA/hers.txt");
    let mut users = start(&mut volume).unwrap();
    create(&mut volume, &mut users, new("Anna")).unwrap();
    finish(&mut volume, &mut users, |_| {}).unwrap();
    assert_eq!(users.get(1).unwrap().folder, "anna2");
    let everything = everything(&mut volume);
    assert_eq!(everything.get("/Users/ANNA/hers.txt").map(String::as_str), Some("/Users/ANNA/hers.txt"));
    assert_eq!(everything.get("/Users/anna2/notes.txt").map(String::as_str), Some("/Home/notes.txt"));
}

/// A tree that is deeper than anybody would think is cleared away.
#[test]
fn a_deep_folder_is_removed_too() {
    let mut volume = with_both();
    let deep = std::format!("/Users/bruno/{}x.txt", "deep/".repeat(60));
    put(&mut volume, &deep);
    let mut users = start(&mut volume).unwrap();
    change(&mut volume, &mut users, |users| users.leave(2, Files::Delete)).unwrap();
    finish(&mut volume, &mut users, |_| {}).unwrap();
    assert_eq!(files(&mut volume), moved(annas, &[]));
}

// --- A list that cannot be read --------------------------------------------------

fn write(volume: &mut TestVolume, file: &str, bytes: &[u8]) {
    Volume::write(volume, file, bytes).unwrap();
}

#[test]
fn the_second_copy_helps() {
    let mut volume = with_both();
    let good = testing::read(&mut volume, FILE).unwrap();
    assert_eq!(testing::read(&mut volume, COPY).unwrap(), good);
    let users = Users::parse(&good).unwrap();
    assert_eq!(load(&mut volume), Loaded { users: Some(users.clone()), trouble: None, save: false });
    let bad = [&good[..good.len() / 2], b""].map(<[u8]>::to_vec);
    for (file, says) in [(FILE, "/System/Users/users.txt: "), (COPY, "/System/Users/users.old: ")] {
        for bytes in &bad {
            write(&mut volume, file, bytes);
            let loaded = load(&mut volume);
            assert_eq!((loaded.users.as_ref(), loaded.save), (Some(&users), true));
            assert!(loaded.trouble.unwrap().starts_with(says));
            start(&mut volume).unwrap();
            assert_eq!(testing::read(&mut volume, file).unwrap(), good, "it is put in order");
        }
        FileSystem::remove(&mut volume, file).unwrap();
        assert_eq!(start(&mut volume).as_ref(), Ok(&users));
        assert_eq!(testing::read(&mut volume, file).unwrap(), good);
    }
    // Both are good and differ: the first one is the newer, and the older one
    // may have a password in it that is not to work any more.
    let mut newer = users;
    newer.set_password(1, Password::Hash("$new".into())).unwrap();
    write(&mut volume, FILE, newer.to_text().as_bytes());
    let loaded = load(&mut volume);
    assert_eq!(loaded, Loaded { users: Some(newer), trouble: None, save: true });
}

/// Nobody is let in by a list that is gone or damaged, whatever else is on the
/// disk of a computer with users.
#[test]
fn without_a_good_copy_nobody_gets_in() {
    let whole = with_both();
    let disk = whole.into_device();
    let good = testing::read(&mut testing::mount(disk.clone()), FILE).unwrap();
    let without_its_end = &good[..good.len() - 1];
    let cut: Vec<Option<&[u8]>> = vec![None, Some(b""), Some(b"D"), Some(without_its_end), Some(b"DuffOS users 2\n")];
    for first in &cut {
        for second in &cut {
            let mut volume = testing::mount(disk.clone());
            for (file, bytes) in [(FILE, first), (COPY, second)] {
                match bytes {
                    None => FileSystem::remove(&mut volume, file).unwrap(),
                    Some(bytes) => write(&mut volume, file, bytes),
                }
            }
            let loaded = load(&mut volume);
            assert_eq!((loaded.users, loaded.save), (None, false), "{first:?} {second:?}");
            assert!(loaded.trouble.is_some());
        }
    }
    // Nor by a disk that does not answer.
    struct Dead;
    impl Volume for Dead {
        fn list(&mut self, _: &str) -> Result<Vec<Metadata>, FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn metadata(&mut self, _: &str) -> Result<Metadata, FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn read(&mut self, _: &str, _: &mut [u8]) -> Result<usize, FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn write(&mut self, _: &str, _: &[u8]) -> Result<(), FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn create_dir(&mut self, _: &str) -> Result<(), FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn remove(&mut self, _: &str) -> Result<(), FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn replace(&mut self, _: &str, _: &str) -> Result<(), FsError> {
            Err(FsError::Corrupt("a test"))
        }
        fn sync(&mut self) -> Result<(), FsError> {
            Err(FsError::Corrupt("a test"))
        }
    }
    assert_eq!(load(&mut Dead).users, None);
}

/// A computer that never had users is not locked because something is there
/// that looks like one.
#[test]
fn whoever_never_had_users_is_not_asked_for_one() {
    for more in [
        &[][..],
        &["/Users/"],
        &["/Users/mine/a.txt"],
        &["/System/Users/"],
        &["/System/Users/users.new"],
        &["/System/Users/notes/a.txt"],
        &["/Users"],
    ] {
        let mut volume = volume(&WITHOUT);
        for path in more {
            put(&mut volume, path);
        }
        assert_eq!(load(&mut volume), Loaded { users: Some(Users::default()), trouble: None, save: false }, "{more:?}");
    }
    // What a user would have left behind says that there was one, and so does a
    // list, however little of it is left.
    for file in [FILE, COPY] {
        let mut volume = volume(&WITHOUT);
        put(&mut volume, file);
        assert_eq!(load(&mut volume).users, None, "{file}");
    }
    for traces in [&["/Users/anna/a.txt", "/docs/a.txt"][..], &["/Home/a.txt", "/System/Users/1/Registry/user.txt"]] {
        let loaded = load(&mut volume(traces));
        assert_eq!(loaded.users, None, "{traces:?}");
    }
}

/// The volume cannot say whether there is a list. Whoever has his files in
/// `/Home`, and nobody else has any, has no users; everything else is no yes.
#[test]
fn a_list_that_is_out_of_reach_locks_out_nobody_who_never_had_one() {
    let mut with_a_home_too = with_both();
    put(&mut with_a_home_too, "/Home/mine.txt");
    for (volume, users) in [
        (volume(&WITHOUT), Some(Users::default())),
        (with_both(), None),
        (with_a_home_too, None),
        (volume(&["/docs/index.txt"]), None),
    ] {
        let mut lost = Cut { lost: true, ..Cut::after(volume, 0) };
        let loaded = load(&mut lost);
        assert_eq!((loaded.users, loaded.save), (users, false));
        assert!(loaded.trouble.unwrap().contains("it cannot be read"));
    }
}

#[test]
fn a_list_can_be_made_again_from_what_is_left() {
    let disk = with_both().into_device();
    let good = testing::read(&mut testing::mount(disk.clone()), FILE).unwrap();
    let users = Users::parse(&good).unwrap();
    let rebuilt = |first: &[u8], second: &[u8]| {
        let mut volume = testing::mount(disk.clone());
        write(&mut volume, FILE, first);
        write(&mut volume, COPY, second);
        rebuild(&mut volume).unwrap()
    };
    // Only the end is missing, or one of the two is whole: everybody is there.
    assert_eq!(rebuilt(&good[..good.len() - 30], b""), users);
    assert_eq!(rebuilt(b"", &good), users);
    // Each has the good half about one of the two.
    let half = good.windows(9).position(|bytes| bytes == b"\nuser = 2").unwrap();
    assert_eq!(rebuilt(&good[..half], &good[half..]), users);
    // A letter is missing in the first copy, and another one in the second.
    let without = |line: &str, letter: usize| {
        let at = good.windows(line.len()).position(|bytes| bytes == line.as_bytes()).unwrap();
        [&good[..at + letter], &good[at + letter + 1..]].concat()
    };
    assert_eq!(rebuilt(&without("password = $a$b", 11), &without("name = Bruno", 1)), users);
    // Both lack the same: he is there, and does not get in.
    let bad = without("password = $a$b", 11);
    let found = rebuilt(&bad, &bad);
    assert_eq!((found.get(1).unwrap().password.clone(), found.len()), (Password::Lost, 2));
    // Nor does one who was to go.
    let mut leaving = users.clone();
    leaving.leave(2, Files::Delete).unwrap();
    let text = leaving.to_text();
    let found = rebuilt(text.trim_end().as_bytes(), b"");
    assert_eq!((found.get(2).unwrap().password.clone(), found.len()), (Password::Lost, 2));
    // Nothing is left but the folders. Everybody is called like his, and nobody
    // gets in with what he used to type.
    let from_folders = rebuilt(b"", b"");
    let found: Vec<_> = from_folders.iter().map(|user| (user.name.as_str(), user.folder.as_str(), user.kind)).collect();
    assert_eq!(found, [("anna", "anna", Kind::Administrator), ("bruno", "bruno", Kind::Standard)]);
    assert!(from_folders.iter().all(|user| user.password == Password::Lost));
    // Whoever is told that he is the owner gets a password, and is in.
    let mut volume = testing::mount(disk.clone());
    let mut mended = from_folders;
    // Two folders of settings and two homes: nobody knows which go together, so
    // these are new numbers.
    assert_eq!(mended.iter().map(|user| user.number).collect::<Vec<_>>(), [3, 4]);
    mended.set_password(3, Password::Hash("$new".into())).unwrap();
    save(&mut volume, &mended).unwrap();
    assert_eq!(start(&mut volume), Ok(mended));
}

/// Whatever chance makes of both copies: a list comes out that can be written
/// and read, with everybody whose folder is there, with an administrator, and
/// nobody in it whom the damage has given an empty password.
#[test]
fn whatever_is_left_makes_a_list() {
    let disk = with_both().into_device();
    let good = testing::read(&mut testing::mount(disk.clone()), FILE).unwrap();
    let mut chance = Chance::new(5);
    for _ in 0..400 {
        let mut volume = testing::mount(disk.clone());
        for file in [FILE, COPY] {
            let mut bytes = good.clone();
            for _ in 0..chance.below(12) {
                let at = chance.below(bytes.len().max(1));
                match chance.below(3) {
                    0 => bytes.splice(at..(at + 1).min(bytes.len()), [chance.below(256) as u8]).for_each(drop),
                    1 => bytes.drain(at..(at + chance.below(80)).min(bytes.len())).for_each(drop),
                    _ => bytes.truncate(at),
                }
            }
            write(&mut volume, file, &bytes);
        }
        let users = rebuild(&mut volume).unwrap();
        let mut folders: Vec<&str> = users.iter().map(|user| user.folder.as_str()).collect();
        folders.sort_unstable();
        assert_eq!(folders, ["anna", "bruno"]);
        assert!(users.administrators().next().is_some());
        assert!(users.iter().all(|user| user.password != Password::None), "{users:?}");
        assert_eq!(Users::parse(users.to_text().as_bytes()), Ok(users));
    }
}

/// The list was lost before the files of the computer were moved to the first
/// user: they are his all the same.
#[test]
fn a_first_user_without_a_folder_is_found_again() {
    let mut volume = volume(&WITHOUT);
    let mut users = start(&mut volume).unwrap();
    create(&mut volume, &mut users, new("Anna")).unwrap();
    let text = users.to_text();
    for file in [FILE, COPY] {
        write(&mut volume, file, &text.as_bytes()[..text.len() - 5]);
    }
    let found = rebuild(&mut volume).unwrap();
    assert_eq!(found, users);
    save(&mut volume, &found).unwrap();
    start(&mut volume).unwrap();
    assert_eq!(files(&mut volume), moved(annas, &[]));
}

#[test]
fn numbers_that_are_there_are_not_given_to_others() {
    // One folder of settings and one home: they belong together.
    let one = rebuild(&mut volume(&["/Users/anna/a.txt", "/System/Users/7/Registry/user.txt"])).unwrap();
    assert_eq!(one.iter().map(|user| (user.number, user.folder.as_str())).collect::<Vec<_>>(), [(7, "anna")]);
    // Two of each: nobody knows which, and nobody gets the settings of another.
    let homes = ["/Users/anna/a.txt", "/Users/bruno/a.txt"];
    let kept = ["/System/Users/3/Registry/user.txt", "/System/Users/5/Registry/user.txt"];
    let two = rebuild(&mut volume(&[homes, kept].concat())).unwrap();
    assert_eq!(two.iter().map(|user| user.number).collect::<Vec<_>>(), [6, 7]);
}
