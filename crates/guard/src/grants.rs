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

use crate::rules::{self, Asker, Need, Verdict, Zone};
use crate::view::{View, below};

/// The folder in the home folder with the data of the programs, a folder for
/// each. What becomes of one when its program is taken off is in `duffos_pack::install::left`.
const DATA: &str = "AppData";
/// Folders in there that belong to the system: what the File Explorer has opened out of an
/// archive, and what waits for a printer. Their names are the id of no other program.
const OF_THE_SYSTEM: [&str; 2] = ["archive", "print"];
/// Stands for whatever is in a folder: no file can be called so.
const ANY_FILE: &str = "*";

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

/// The files that the one at `path` can be on the way to, by its name. What comes from the network, and what
/// is printed into a file, is called like the file that it is to be with `.part` behind it as long as it is
/// not whole. There can be a number in front of that, and beside it lies a note that ends in `.part.txt`.
fn on_the_way_to(path: &str) -> impl Iterator<Item = &str> {
    let has_ending = |ending: &str| {
        let at = path.len().checked_sub(ending.len()).filter(|at| path.is_char_boundary(*at))?;
        path[at..].eq_ignore_ascii_case(ending).then_some(&path[..at])
    };
    let target = has_ending(".part").or_else(|| has_ending(".part.txt")).filter(|target| !target.ends_with(path::SEPARATOR));
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let without_number = target.and_then(|target| target.rsplit_once('.')).filter(|(_, number)| is_number(number));
    [target, without_number.map(|(target, _)| target)].into_iter().flatten()
}

impl Grant {
    /// Whether it says yes to doing this with the file at `path`, a disk path.
    ///
    /// Who may write a file may also write the one that is to take its place, which
    /// lies beside it until it is whole ([`on_the_way_to`]).
    pub(crate) fn covers(&self, path: &str, need: Need) -> bool {
        let is_it = below(path, &self.path).is_some_and(|rest| self.tree || rest.is_empty());
        let takes_its_place = || on_the_way_to(path).any(|target| below(target, &self.path) == Some(""));
        if is_it { self.write || need == Need::Read } else { self.write && !self.tree && takes_its_place() }
    }

    /// What `giver` can give another program of the file or folder at `path`, a
    /// disk path that was looked up ([`rules::resolve`]): what he may do with
    /// it himself. Nobody gives everything there is, or all other volumes, in
    /// one go. And who was given a folder without what is in it, as somebody is
    /// who may make one, does not give what is in it (`tree`).
    pub fn by(giver: &Asker<'_>, path: &str, tree: bool) -> Option<Grant> {
        let inside = tree.then(|| path::join(path, ANY_FILE));
        let may = |need| {
            [Some(path), inside.as_deref()].into_iter().flatten().all(|path| rules::file(giver, path, need) == Verdict::Yes)
        };
        let too_much = tree && rules::holds_volumes(path);
        (may(Need::Read) && !too_much).then(|| Grant { path: String::from(path), tree, write: may(Need::Write) })
    }

    /// Whether it lets a program do anything that it could not do without it: it
    /// need not be kept if not, and nobody has to be told of it.
    pub fn opens_something(&self, view: &View) -> bool {
        match rules::zone(view, &self.path) {
            Zone::Home | Zone::Bin | Zone::Volumes | Zone::Elsewhere => true,
            Zone::Open => self.write,
            Zone::Temporary | Zone::System | Zone::Sealed | Zone::Keys | Zone::Secret | Zone::OtherHomes => false,
        }
    }

    /// Whether it is about the very file or folder at `path`, and not about what is in it or beside it.
    pub fn is_for(&self, path: &str) -> bool {
        below(path, &self.path) == Some("")
    }

    /// Whether this one says yes to everything that `other` says yes to.
    pub fn holds(&self, other: &Grant) -> bool {
        (self.tree || !other.tree) && self.covers(&other.path, if other.write { Need::Write } else { Need::Read })
    }
}

/// The folder with the data of the program that has this id, a disk path. `None` if nobody has
/// a home folder, or the id cannot be the name of such a folder.
pub fn data_folder(view: &View, id: &str) -> Option<String> {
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
