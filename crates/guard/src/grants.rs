//! Files the user gives a program.
//!
//! Where the user points at a file is where he gives a permission: he names it
//! behind the name of a program, drops it on a window, chooses it in the panel
//! of the system. The program may use that file from then on, until it ends,
//! whatever else it may or may not do. What a program always has, its own
//! folder and its own file, it has in the same way.
//!
//! A grant never opens what is closed to every program ([`crate::rules`]), and
//! whoever gives one can give no more than he may do himself.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{Metadata, path};

use crate::rules::{self, Asker, Need, Verdict};
use crate::view::{View, below};

/// The folder in the home folder with the data of the programs, a folder for
/// each.
const DATA: &str = "AppData";

/// A file, or a folder with all that is in it, that one running program may
/// use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    /// The disk path.
    pub path: String,
    /// Whether what is below the path belongs to it.
    pub tree: bool,
    /// Whether it may be changed too.
    pub write: bool,
}

impl Grant {
    /// Whether it says yes to doing this with the file at `path`, a disk path.
    pub(crate) fn covers(&self, path: &str, need: Need) -> bool {
        (self.write || need == Need::Read) && below(path, &self.path).is_some_and(|rest| self.tree || rest.is_empty())
    }

    /// What `giver` can give another program of the file or folder at `path`, a
    /// disk path that was looked up ([`rules::resolve`]): what he may do with
    /// it himself. Nobody gives everything there is, or all other volumes, in
    /// one go.
    pub fn by(giver: &Asker<'_>, path: &str, tree: bool) -> Option<Grant> {
        let may = |need| rules::file(giver, path, need) == Verdict::Yes;
        let too_much = tree && rules::holds_volumes(path);
        (may(Need::Read) && !too_much).then(|| Grant { path: String::from(path), tree, write: may(Need::Write) })
    }
}

/// What a program has without asking: the folder with its data, its own file,
/// and the folder it was installed in, if it was. `id` is the name in its note
/// if it is really its own: one that another program has gives it no folder.
/// `file` and `installed` are disk paths.
pub fn of_program(view: &View, id: Option<&str>, file: &str, installed: Option<&str>) -> Vec<Grant> {
    let mut grants = Vec::new();
    // The name becomes that of a folder, so it is looked at once more here.
    let is_plain = |id: &&str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if let (Some(home), Some(id)) = (view.home(), id.filter(is_plain)) {
        grants.push(Grant { path: path::join(&path::join(home, DATA), id), tree: true, write: true });
    }
    grants.push(Grant { path: String::from(file), tree: false, write: false });
    if let Some(folder) = installed {
        grants.push(Grant { path: String::from(folder), tree: true, write: false });
    }
    grants
}

/// A file or a folder that a word behind the name of a program means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// The disk path.
    pub path: String,
    pub is: Is,
}

/// What is there under a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    File,
    Folder,
    /// Nothing yet, in a folder that is there: the program may make it.
    New,
}

/// What `argument` means to a program that starts in `folder`, a shown path.
/// `None` if it means no file at all: most words behind the name of a program
/// do not. `look` tells what is at a disk path.
pub fn named<E>(
    view: &View,
    folder: &str,
    argument: &str,
    mut look: impl FnMut(&str) -> Result<Option<Metadata>, E>,
) -> Result<Option<Named>, E> {
    if argument.is_empty() {
        return Ok(None);
    }
    let path = rules::resolve(view, &view.to_disk(&path::normalize(folder, argument)), &mut look)?;
    let is = match look(&path)? {
        Some(found) if found.is_dir => Is::Folder,
        Some(_) => Is::File,
        None if look(path::parent(&path))?.is_some_and(|parent| parent.is_dir) => Is::New,
        None => return Ok(None),
    };
    Ok(Some(Named { path, is }))
}

#[cfg(test)]
mod tests;
