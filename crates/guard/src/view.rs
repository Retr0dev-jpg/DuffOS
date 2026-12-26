//! Whose Home is `/Home`.
//!
//! Every program calls the folder of the user `/Home`, and always has. Once a
//! computer has users, each has a folder of his own, and `/Home` is the one of
//! whoever is signed in. The same goes for the Recycle Bin.
//!
//! So there are two kinds of paths: the **shown** one, which programs use and
//! windows show, and the **disk** path, which says where that is. A [`View`]
//! makes one of the other, in the one place where the kernel takes a path from
//! a program. Everything behind that place, the rules above all, works with
//! disk paths.
//!
//! | Shown | On the disk |
//! |---|---|
//! | `/Home/notes.txt` | `/Users/anna/notes.txt` |
//! | `/System/Recycle/1.txt` | `/System/Users/1/Recycle/1.txt` |
//! | everything else | the same |

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::access::{FIRST_USER, NOBODY};
use duffos_fs::Metadata;
use duffos_fs::path::{self, LeadsTo};

/// The home folder as it is shown, and as it is on a computer without
/// accounts.
pub const HOME: &str = "/Home";
/// The folder with the homes of the users.
pub const HOMES: &str = "/Users";
/// The Recycle Bin as it is shown, and as it is on a computer without
/// accounts.
pub const BIN: &str = "/System/Recycle";
/// The folder with what the system keeps for each user, and their list.
pub const KEPT: &str = "/System/Users";
/// The names in the folder of a user in [`KEPT`].
pub const KEPT_BIN: &str = "Recycle";
pub const KEPT_REGISTRY: &str = "Registry";
/// The folders on the disk that are only there where there are accounts.
pub const FOLDERS_OF_USERS: [&str; 2] = [HOMES, KEPT];

/// The home folder of a user, on the disk.
pub fn home_of(folder: &str) -> String {
    path::join(HOMES, folder)
}

/// The folder of a user in [`KEPT`].
pub fn kept_of(number: u16) -> String {
    format!("{KEPT}/{number}")
}

/// Whether two names mean the same file, as the volume compares them.
pub(crate) fn same(a: &str, b: &str) -> bool {
    path::leads_to(a, b) == LeadsTo::Yes
}

/// What is left of `path` below `folder`, both normalized: empty for the folder
/// itself, `None` for what is not in it.
pub(crate) fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let mut rest = if path == path::ROOT { "" } else { path };
    for name in path::components(folder) {
        let inside = rest.strip_prefix(path::SEPARATOR)?;
        let end = inside.find(path::SEPARATOR).unwrap_or(inside.len());
        if !same(&inside[..end], name) {
            return None;
        }
        rest = &inside[end..];
    }
    Some(rest)
}

/// What is left of `path` below a folder where a repair of the volume has put what had lost its
/// own: `/Recovered`, or `/Recovered 2` of the next repair. Otherwise like [`below`].
pub(crate) fn below_recovered(path: &str) -> Option<&str> {
    let inside = path.strip_prefix(path::SEPARATOR)?;
    let (name, rest) = inside.split_at(inside.find(path::SEPARATOR).unwrap_or(inside.len()));
    path::is_recovered(name).then_some(rest)
}

/// Whether a file is a user's by its path on the disk alone, where nobody knows who uses the
/// computer: before the users are read, and on a volume that is from another computer. If the
/// volume `has_users`, one of the [`FOLDERS_OF_USERS`], that goes for what a repair has found
/// without a folder as well.
pub fn is_of_a_user(disk_path: &str, has_users: bool) -> bool {
    let recovered = below_recovered(disk_path).filter(|_| has_users);
    let mut inside = FOLDERS_OF_USERS.iter().filter_map(|folder| below(disk_path, folder)).chain(recovered);
    inside.any(|rest| !rest.is_empty())
}

/// Whose files are shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    accounts: bool,
    /// The number of the user, if somebody is signed in.
    user: Option<u16>,
    /// Where the home folder and the Recycle Bin are on the disk, if there are
    /// any for whoever is signed in.
    home: Option<String>,
    bin: Option<String>,
}

impl View {
    /// The computer is used without accounts: every path is what it says.
    pub fn without_accounts() -> Self {
        Self { accounts: false, user: None, home: Some(String::from(HOME)), bin: Some(String::from(BIN)) }
    }

    /// There are users, and none of them is signed in. Nothing is `/Home`.
    pub fn of_nobody() -> Self {
        Self { accounts: true, user: None, home: None, bin: None }
    }

    /// The user with this number is signed in, whose folder in [`HOMES`] is
    /// called `folder`.
    pub fn of_user(number: u16, folder: &str) -> Self {
        let bin = path::join(&kept_of(number), KEPT_BIN);
        Self { accounts: true, user: Some(number), home: Some(home_of(folder)), bin: Some(bin) }
    }

    /// Whether this computer has users.
    pub fn has_accounts(&self) -> bool {
        self.accounts
    }

    /// The number that the files of whoever uses the computer have on a volume with rights.
    pub fn owner(&self) -> u32 {
        match self.user {
            Some(number) => u32::from(number),
            None if self.accounts => NOBODY,
            None => FIRST_USER,
        }
    }

    /// Whether what the file at `path` is called, a normalized path as it is shown, is one
    /// user's own affair: it lies in his home folder, or in that of somebody else, or in the
    /// bin, or was found without a folder by a repair. The log, which everybody can read, does not
    /// name such a file. On a computer without accounts there is nobody else who could read it.
    pub fn is_private(&self, path: &str) -> bool {
        let mut inside = [HOME, HOMES, BIN, KEPT].iter().filter_map(|folder| below(path, folder)).chain(below_recovered(path));
        self.accounts && inside.any(|rest| !rest.is_empty())
    }

    /// Where the home folder is on the disk, if there is one.
    pub fn home(&self) -> Option<&str> {
        self.home.as_deref()
    }

    /// Where the Recycle Bin is on the disk.
    pub fn bin(&self) -> Option<&str> {
        self.bin.as_deref()
    }

    /// The folders that are shown elsewhere than they are: as they are shown,
    /// and where they are.
    fn moved(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let folders = [(HOME, self.home()), (BIN, self.bin())];
        folders.into_iter().filter(|_| self.accounts).filter_map(|(shown, disk)| Some((shown, disk?)))
    }

    /// Where the file is on the disk that is shown as `shown`, a normalized
    /// absolute path.
    pub fn to_disk(&self, shown: &str) -> String {
        self.moved()
            .find_map(|(from, to)| Some(String::from(to) + below(shown, from)?))
            .unwrap_or_else(|| String::from(shown))
    }

    /// How a file is shown that is at `disk`: the way back.
    pub fn to_shown(&self, disk: &str) -> String {
        self.moved()
            .find_map(|(to, from)| Some(String::from(to) + below(disk, from)?))
            .unwrap_or_else(|| String::from(disk))
    }

    /// Makes the list of a folder of the disk the one that is shown: `Home`
    /// stands in the place of the folder with all homes, and the Recycle Bin
    /// in that of what is kept for the users, so the list is as long as it
    /// was. `folder` is the shown path.
    pub fn show_in(&self, folder: &str, entries: &mut Vec<Metadata>) {
        for (shown, inside) in [(HOME, HOMES), (BIN, KEPT)] {
            if !self.moved().any(|(moved, _)| moved == shown) || below(folder, path::parent(shown)) != Some("") {
                continue;
            }
            let named = |path| path::file_name(path).unwrap_or_default();
            // One of that name on the disk is not the one that is shown. There
            // is none, unless something went wrong when the users came.
            entries.retain(|entry| !same(&entry.name, named(shown)));
            if let Some(entry) = entries.iter_mut().find(|entry| entry.is_dir && same(&entry.name, named(inside))) {
                entry.name = String::from(named(shown));
            }
        }
    }
}

#[cfg(test)]
mod tests;
