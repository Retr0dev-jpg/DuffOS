//! Whose files and settings go along with a system that is copied.
//!
//! On a computer with accounts the files of a user lie in a folder of his own, and what he
//! has set lies in another. A new system can have either of two things from it:
//!
//! * **the things of the one who installs it** ([`OneUser`]). The new system has no accounts
//!   yet, so his files lie where such a system looks for them, and his settings are those
//!   of the computer. Nothing of the others goes along, and no password.
//! * **everybody's** ([`AllUsers`]): the new system has the same accounts, and each of the
//!   users signs in there as here.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::access::{FIRST_USER, SYSTEM};
use duffos_fs::{Access, FsError, Metadata};
use duffos_registry::{Entry, Registry, key, system};

use crate::source::{REGISTRY_FOLDER, Source, is_in};

/// Who has used the system that is copied. What the new one asks at its first start depends on
/// it as well.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum People {
    /// Nobody for long: it runs from a medium.
    Nobody,
    /// Whoever sits before the computer. It has no accounts.
    #[default]
    Everybody,
    /// One of its users, of whom alone it is.
    One,
    /// All of its users, with their accounts.
    All,
}

/// The names of the folders as a program sees them for the user who is signed in, and as they
/// are called where they lie for all of them.
const FOLDERS: [(&str, &str, &str); 2] = [("/", "Home", "Users"), ("/System", "Recycle", "Users")];

/// Whether a file or folder of the registry, by its path below the folder of that, is of
/// whoever uses the computer and not of the computer.
fn is_personal(name: &str) -> bool {
    let is_of_a_program = key::is_under(&key::lower(name), key::APPS);
    is_of_a_program || key::branch_of_file(name).is_some_and(|branch| key::is_personal(&branch))
}

/// A system with accounts as the one who is signed in uses it: `/Home` is his folder, and what
/// he has set lies with the settings of the computer, as on a system without accounts.
pub struct OneUser<'a> {
    /// The system as a program sees it that runs for him.
    system: &'a mut dyn Source,
    /// The folder with what he has set.
    settings: String,
}

impl<'a> OneUser<'a> {
    pub fn new(system: &'a mut dyn Source, settings: String) -> Self {
        Self { system, settings }
    }

    /// Where a file or folder lies.
    fn place(&self, path: &str) -> String {
        let below = path.get(REGISTRY_FOLDER.len()..).filter(|_| is_in(path, REGISTRY_FOLDER)).unwrap_or_default();
        if is_personal(below.trim_start_matches('/')) { [&self.settings, below].concat() } else { path.into() }
    }
}

impl Source for OneUser<'_> {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        let mut entries = self.system.list(&self.place(folder))?;
        if folder.eq_ignore_ascii_case(REGISTRY_FOLDER) {
            entries.retain(|entry| !is_personal(&entry.name));
            match self.system.list(&self.settings) {
                Ok(own) => entries.extend(own.into_iter().filter(|entry| is_personal(&entry.name))),
                // He has never set anything.
                Err(FsError::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(entries)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        self.system.read(&self.place(path), at, into)
    }

    /// The numbers of the users do not go along: on the new system they begin anew. What kept his
    /// here would be somebody else's there, as soon as so many have an account.
    fn access(&mut self, path: &str) -> Option<Access> {
        let access = self.system.access(&self.place(path))?;
        Some(if access.owner == SYSTEM { access } else { Access { owner: FIRST_USER, ..access } })
    }

    fn people(&self) -> People {
        People::One
    }
}

/// A system with accounts with the files of all its users, each in the place where they are.
pub struct AllUsers<'a> {
    /// The system as a program sees it that runs for one of them.
    system: &'a mut dyn Source,
}

impl<'a> AllUsers<'a> {
    pub fn new(system: &'a mut dyn Source) -> Self {
        Self { system }
    }
}

impl Source for AllUsers<'_> {
    fn list(&mut self, folder: &str) -> Result<Vec<Metadata>, FsError> {
        let mut entries = self.system.list(folder)?;
        for (_, shown, called) in FOLDERS.iter().filter(|(of, ..)| folder.eq_ignore_ascii_case(of)) {
            if let Some(entry) = entries.iter_mut().find(|entry| entry.is_dir && entry.name.eq_ignore_ascii_case(shown)) {
                entry.name = String::from(*called);
            }
        }
        Ok(entries)
    }

    fn read(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, FsError> {
        self.system.read(path, at, into)
    }

    fn access(&mut self, path: &str) -> Option<Access> {
        self.system.access(path)
    }

    fn people(&self) -> People {
        People::All
    }
}

/// Makes what a user had set for himself what holds for the computer: on one without accounts
/// programs look for the settings there, and a value for nobody would hide what they change.
/// What is no setting of the computer stays the user's.
pub(crate) fn settle(registry: &mut Registry) {
    let own: Vec<Entry> = registry.list(key::USER).into_iter().flatten().cloned().collect();
    for Entry { key, value } in own {
        if let Some(common) = system::common(&key) {
            // Both keys are of the kind that the registry takes: they come from there.
            let _ = registry.set(&common, value);
            let _ = registry.remove(&key);
        }
    }
    // Who was before the computer last is of no use to one without accounts.
    let _ = registry.remove(system::security::LAST_USER);
}
