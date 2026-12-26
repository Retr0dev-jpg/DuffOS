//! Files that the user chooses for this program, in a panel that belongs to the system.
//!
//! A program that is not of the system may use the files that the user has given it, and more only
//! with a permission. It need not ask for one to open a file that the user has chosen here: the
//! system knows what that is, and lets the program use it until it ends. A program with a window has the
//! two functions [`pick_file`](crate::gui::widgets::pick_file) and
//! [`pick_folder`](crate::gui::widgets::pick_folder) for that. This is what is below them, for one that waits
//! for the answer in its own way.

use duffos_abi::{Error, PickRequest, call, pick};

use crate::process::Child;
use crate::sys;

/// What the user is to choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A file that is there, to be read, and to be written if the user may write it.
    File,
    /// The name for a file that is to be written. If there is one of that name already, the
    /// program asks before it writes over it.
    Name,
    /// A folder, with all that is in it.
    Folder,
}

/// Shows the panel in front of a window of this program: `window` is its number, or zero for the main
/// window. It begins with `folder`, or in the home folder if that is empty, and offers `name`.
/// The panel is there until the program that is returned ends. What that has
/// written then is the path; nothing, if the user has chosen nothing. To call it off, end it
/// ([`Child::kill`]).
///
/// [`Error::Busy`] if there is such a panel for this program already.
pub fn begin(wanted: Wanted, window: u32, folder: &str, name: &str) -> Result<Child, Error> {
    let ((folder, folder_len), (name, name_len)) = (sys::span(folder.as_bytes()), sys::span(name.as_bytes()));
    let flags = match wanted {
        Wanted::File => 0,
        Wanted::Name => pick::SAVE,
        Wanted::Folder => pick::FOLDER,
    };
    let request =
        PickRequest { folder, name, folder_len: folder_len as u32, name_len: name_len as u32, window, flags };
    let arguments = [(&raw const request) as u64, size_of::<PickRequest>() as u64, 0, 0, 0, 0];
    // SAFETY: the kernel only reads the record, and the two texts that it names.
    unsafe { sys::ask(call::PICK_FILE, arguments) }.map(|id| Child::numbered(id as u32))
}

/// The user has chosen the file at `path`: for the program of the system that shows the panel. The error
/// says why the one who has asked cannot have that. Then another one can be chosen.
pub fn finish(path: &str) -> Result<(), Error> {
    let (path, path_len) = sys::span(path.as_bytes());
    // SAFETY: the kernel only reads the path.
    unsafe { sys::ask(call::PICK_DONE, [path, path_len, 0, 0, 0, 0]) }.map(|_| ())
}
