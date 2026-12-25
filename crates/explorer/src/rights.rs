//! Whose a file is and who may do what with it: in words, as the user types it, and
//! changed for everything in a folder at once.
//!
//! What the rights are and whom they hold back is with the volume
//! ([`duffos_fs::access`]); not every one keeps them.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fs::access::SYSTEM;
use duffos_fs::{Access, FsError, path};
use duffos_lang::{t, tf, tr};

use crate::Files;
use crate::ops::Halt;

/// What the owner of something can do with it, or what all others can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Can {
    pub read: bool,
    pub write: bool,
}

impl Can {
    /// What the owner can do.
    pub fn owner(access: Access) -> Self {
        Self { read: access.mode & Access::OWNER_READS != 0, write: access.mode & Access::OWNER_WRITES != 0 }
    }

    /// What everybody else can do.
    pub fn others(access: Access) -> Self {
        Self { read: access.mode & Access::OTHERS_READ != 0, write: access.mode & Access::OTHERS_WRITE != 0 }
    }

    /// The mode for something with which the owner can do the one and all others the other.
    pub fn mode(owner: Self, others: Self) -> u16 {
        let bits = [
            (owner.read, Access::OWNER_READS),
            (owner.write, Access::OWNER_WRITES),
            (others.read, Access::OTHERS_READ),
            (others.write, Access::OTHERS_WRITE),
        ];
        bits.into_iter().filter(|(can, _)| *can).fold(0, |mode, (_, bit)| mode | bit)
    }

    /// In words that go on from "can:".
    pub fn in_words(self) -> &'static str {
        match (self.read, self.write) {
            (true, true) => tr("read and change"),
            (true, false) => tr("only read"),
            (false, true) => tr("only change"),
            (false, false) => tr("nothing"),
        }
    }

    /// As the command prompt shows it and takes it: `rw`, `r-`, `-w`, `--`.
    pub fn letters(self) -> &'static str {
        match (self.read, self.write) {
            (true, true) => "rw",
            (true, false) => "r-",
            (false, true) => "-w",
            (false, false) => "--",
        }
    }

    /// Reads such letters, which may leave out a `-`.
    pub fn from_letters(word: &str) -> Option<Self> {
        let known = word.chars().all(|letter| matches!(letter, 'r' | 'w' | '-'));
        let is_twice = |letter| word.matches(letter).count() > 1;
        (known && !word.is_empty() && !is_twice('r') && !is_twice('w'))
            .then(|| Self { read: word.contains('r'), write: word.contains('w') })
    }
}

/// What the user with this number is called. `users` are the numbers and the names of
/// those there are: none on a computer without accounts.
pub fn owner_name(owner: u32, users: &[(u32, String)]) -> String {
    match users.iter().find(|(number, _)| *number == owner) {
        Some((_, name)) => name.clone(),
        None if owner == SYSTEM => String::from("DuffOS"),
        None if users.is_empty() => String::from(tr("whoever uses the computer")),
        None => tf!("a user who is gone ({number})", number = owner),
    }
}

/// What is to become of the rights of something. What is `None` stays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub owner: Option<u32>,
    pub owner_can: Option<Can>,
    pub others_can: Option<Can>,
}

impl Change {
    /// What it has afterwards.
    pub fn of(self, before: Access) -> Access {
        let owner_can = self.owner_can.unwrap_or(Can::owner(before));
        let others_can = self.others_can.unwrap_or(Can::others(before));
        Access { owner: self.owner.unwrap_or(before.owner), mode: Can::mode(owner_can, others_can) }
    }

    /// Changes the rights of the thing at `target`, and with `inside` those of everything in
    /// it, and answers how many things have other ones now. If something cannot be done the
    /// rest is left, and the error comes with the path it is about.
    pub fn apply(
        self,
        files: &mut dyn Files,
        target: &str,
        inside: bool,
        go_on: &mut dyn FnMut() -> bool,
    ) -> Result<u32, (String, Halt)> {
        let is_folder = files.metadata(target).map_err(|error| (target.into(), error.into()))?.is_dir;
        // Whoever closes a folder to himself does what is in it first, and whoever opens one
        // has to open it before he gets in. So a folder comes twice: with what is in it still
        // to come, and with all of that done.
        let folders_last = self.owner_can.is_some_and(|can| !can.read);
        let mut changed = 0;
        let mut pending = vec![(String::from(target), is_folder && inside)];
        while let Some((path, is_open)) = pending.pop() {
            if !go_on() {
                return Err((path, Halt::Stopped));
            }
            let fail = |error: FsError| (path.clone(), Halt::Error(error));
            if !(is_open && folders_last) {
                changed += u32::from(self.one(files, &path).map_err(fail)?);
            }
            if is_open {
                let entries = files.list(&path).map_err(fail)?;
                let within: Vec<_> =
                    entries.iter().map(|entry| (path::join(&path, &entry.name), entry.is_dir)).collect();
                if folders_last {
                    pending.push((path, false));
                }
                pending.extend(within);
            }
        }
        Ok(changed)
    }

    /// Changes the rights of one thing. Answers whether they are other ones now.
    fn one(self, files: &mut dyn Files, path: &str) -> Result<bool, FsError> {
        let before = files.access(path)?;
        let after = self.of(before);
        if after == before {
            return Ok(false);
        }
        // Whoever may change the one need not be allowed to change the other.
        let owner = (after.owner != before.owner).then_some(after.owner);
        let mode = (after.mode != before.mode).then_some(after.mode);
        files.set_access(path, owner, mode)?;
        Ok(true)
    }
}

/// What files answer that are on a volume without rights, or on none.
pub(crate) const NOT_KEPT: FsError = FsError::Unsupported(t!("its file system does not do this"));

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    use duffos_fs::{Metadata, WriteMode};

    use super::*;

    /// A folder in a folder with a file in each, and the order in which they are touched.
    /// A folder that its owner cannot read cannot be listed.
    struct Few {
        access: BTreeMap<&'static str, Access>,
        order: Vec<String>,
    }

    const THINGS: [(&str, bool); 4] = [("/a", true), ("/a/b", true), ("/a/b/deep.txt", false), ("/a/top.txt", false)];
    const ALL: Access = Access { owner: 1, mode: 15 };
    const READ_AND_CHANGE: Can = Can { read: true, write: true };
    const NOTHING: Can = Can { read: false, write: false };

    fn few() -> Few {
        Few { access: THINGS.iter().map(|(path, _)| (*path, ALL)).collect(), order: Vec::new() }
    }

    impl Few {
        fn is_open(&self, path: &str) -> bool {
            THINGS.iter().filter(|(folder, _)| path.starts_with(&alloc::format!("{folder}/"))).all(|(folder, _)| Can::owner(self.access[folder]).read)
        }
    }

    impl Files for Few {
        fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
            if !Can::owner(self.access[folder]).read || !self.is_open(folder) {
                return Err(FsError::NotAllowed("closed"));
            }
            let inside = THINGS.iter().filter(|(path, _)| path::parent(path) == folder);
            Ok(inside.map(|(path, is_dir)| Metadata { name: path::file_name(path).unwrap().into(), is_dir: *is_dir, size: 0, modified: None }).collect())
        }
        fn metadata(&mut self, path: &str) -> Result<Metadata, FsError> {
            let (_, is_dir) = THINGS.iter().find(|(there, _)| *there == path).ok_or(FsError::NotFound)?;
            Ok(Metadata { name: String::new(), is_dir: *is_dir, size: 0, modified: None })
        }
        fn access(&mut self, path: &str) -> Result<Access, FsError> {
            if self.is_open(path) { Ok(self.access[path]) } else { Err(FsError::NotAllowed("closed")) }
        }
        fn set_access(&mut self, path: &str, owner: Option<u32>, mode: Option<u16>) -> Result<(), FsError> {
            if !self.is_open(path) || self.order.len() == 9 {
                return Err(FsError::NotAllowed("closed"));
            }
            self.order.push(path.into());
            let access = self.access.values_mut().zip(THINGS).find(|(_, (there, _))| *there == path).unwrap().0;
            *access = Access { owner: owner.unwrap_or(access.owner), mode: mode.unwrap_or(access.mode) };
            Ok(())
        }
        fn read_at(&mut self, _: &str, _: u64, _: &mut [u8]) -> Result<usize, FsError> {
            unreachable!()
        }
        fn write(&mut self, _: &str, _: &[u8], _: WriteMode) -> Result<(), FsError> {
            unreachable!()
        }
        fn create_dir(&mut self, _: &str) -> Result<(), FsError> {
            unreachable!()
        }
        fn remove(&mut self, _: &str) -> Result<(), FsError> {
            unreachable!()
        }
        fn rename(&mut self, _: &str, _: &str) -> Result<(), FsError> {
            unreachable!()
        }
        fn sync(&mut self, _: &str) -> Result<(), FsError> {
            unreachable!()
        }
    }

    #[test]
    fn letters_and_bits_say_the_same() {
        for mode in 0..16 {
            let access = Access { owner: 1, mode };
            let (owner, others) = (Can::owner(access), Can::others(access));
            assert_eq!(Can::mode(owner, others), mode);
            assert_eq!([owner, others].map(|can| Can::from_letters(can.letters())), [Some(owner), Some(others)]);
        }
        assert_eq!(Can::from_letters("r"), Some(Can { read: true, write: false }));
        assert_eq!(Can::from_letters("-"), Some(NOTHING));
        for wrong in ["", "x", "rr", "rwx", "7", "RW"] {
            assert_eq!(Can::from_letters(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn an_owner_has_a_name() {
        let users = [(1, String::from("Anna")), (2, String::from("Bruno"))];
        assert_eq!([0, 2, 7].map(|owner| owner_name(owner, &users)), ["DuffOS", "Bruno", "a user who is gone (7)"]);
        assert_eq!([0, 1].map(|owner| owner_name(owner, &[])), ["DuffOS", "whoever uses the computer"]);
    }

    #[test]
    fn a_folder_is_opened_from_outside_and_closed_from_inside() {
        let mut files = few();
        let closed = Change { owner_can: Some(NOTHING), ..Change::default() };
        assert_eq!(closed.apply(&mut files, "/a", true, &mut || true), Ok(4));
        assert_eq!(files.order.last().unwrap(), "/a");
        assert!(files.access.values().all(|access| *access == Access { owner: 1, mode: 12 }));
        files.order.clear();
        let opened = Change { owner_can: Some(READ_AND_CHANGE), ..Change::default() };
        assert_eq!(opened.apply(&mut files, "/a", true, &mut || true), Ok(4));
        assert_eq!(files.order[0], "/a");
        // There is nothing left to change, so nothing is written.
        assert_eq!(opened.apply(&mut files, "/a", true, &mut || true), Ok(0));
        assert_eq!(files.order.len(), 4);
    }

    #[test]
    fn only_what_was_named_is_changed_and_what_fails_is_named() {
        let mut files = few();
        let given = Change { owner: Some(2), others_can: Some(NOTHING), ..Change::default() };
        assert_eq!(given.apply(&mut files, "/a", false, &mut || true), Ok(1));
        assert_eq!(files.access["/a"], Access { owner: 2, mode: 3 });
        assert_eq!(files.access["/a/top.txt"], ALL);
        assert_eq!(given.apply(&mut files, "/b", true, &mut || true), Err(("/b".into(), Halt::Error(FsError::NotFound))));
        assert_eq!(given.apply(&mut files, "/a", true, &mut || false), Err(("/a".into(), Halt::Stopped)));
        files.order.resize(9, String::new());
        let refused = given.apply(&mut files, "/a/b/deep.txt", true, &mut || true);
        assert_eq!(refused, Err(("/a/b/deep.txt".into(), Halt::Error(FsError::NotAllowed("closed")))));
    }
}
