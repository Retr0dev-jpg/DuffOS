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
/// Folders in there that belong to the system: what the File Explorer has opened out of an
/// archive, and what waits for a printer. Their names are the id of no other program.
const OF_THE_SYSTEM: [&str; 2] = ["archive", "print"];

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

/// The folder with the data of the program that has this id, a disk path. `None` if nobody has
/// a home folder, or the id cannot be the name of such a folder.
fn data_folder(view: &View, id: &str) -> Option<String> {
    // The name becomes that of a folder, so it is looked at once more here.
    let is_plain = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    let is_free = !OF_THE_SYSTEM.iter().any(|name| name.eq_ignore_ascii_case(id));
    let home = view.home().filter(|_| is_plain && is_free)?;
    Some(path::join(&path::join(home, DATA), id))
}

/// The folders that are to be made, one after the other, so that the program with this `id` can put
/// something at `path`, a disk path: none if that is not in the folder with its data. The system makes
/// them when they are wanted, because the program may not even look into the folder that they are in.
pub fn folders_for_data(view: &View, id: &str, path: &str) -> Vec<String> {
    let Some(folder) = data_folder(view, id) else {
        return Vec::new();
    };
    let parent = String::from(path::parent(&folder));
    match below(path, &folder) {
        None => Vec::new(),
        // The program makes its folder itself, if it wants to have it.
        Some("") => Vec::from([parent]),
        Some(_) => Vec::from([parent, folder]),
    }
}

/// What a program has without asking: the folder with its data, its own file, with
/// the one that has its texts in this `language` if that lies where a package has it, and the folder it
/// was installed in, if it was. `id` is the name in its note
/// if it is really its own: one that another program has gives it no folder.
/// `file` and `installed` are disk paths.
pub fn of_program(view: &View, id: Option<&str>, file: &str, installed: Option<&str>, language: &str) -> Vec<Grant> {
    let mut grants = Vec::new();
    if let Some(path) = id.and_then(|id| data_folder(view, id)) {
        grants.push(Grant { path, tree: true, write: true });
    }
    // Every program looks for its texts when it begins. Nobody is to be asked about files for that.
    let texts = path::join(path::parent(file), &duffos_lang::files::own(language));
    grants.extend([String::from(file), texts].map(|path| Grant { path, tree: false, write: false }));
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
