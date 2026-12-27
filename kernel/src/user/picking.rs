//! Letting the user choose a file for a program.
//!
//! The panel for that belongs to the system: another program shows it ([`CHOOSER`]), in a window of its own
//! in front of the one that asks. It does what the user wants and sees all his files. The one that
//! asks sees nothing of it. It is told what the user has chosen, and has that from then on
//! ([`crate::rights::files::choose`]).
//!
//! The panel is a child of the program that asks, like one that it has started itself, and what was chosen is
//! what it writes. So waiting for it, calling it off and reading the answer need no calls of their own. But a
//! program can start the same file itself, with the same words behind it, and it is then a panel for
//! nobody: only [`begin`] says for whom it is.

use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_abi::{Error, FOREVER, PickRequest, pick};
use duffos_fs::path;
use duffos_registry::programs;

use super::access::{Named, copy_in, path_in, text_in};
use super::process::Process;
use super::syscall::hold;
use super::{files as handles, start, windows};
use crate::gui::window::BACKDROP_ID;
use crate::rights::files::{self, Wanted};
use crate::time;

/// The program of the system that shows the panel, and what it is told to have it do that.
const CHOOSER: &str = "message";
const PICK: &str = "--pick";
/// Where the user begins to choose if the program does not say: in his own files.
const FIRST_FOLDER: &str = "/Home";
/// The size of the panel in pixels, where the screen has room for that.
const PANEL: (usize, usize) = (520, 430);

/// For whom a program shows the panel.
#[derive(Clone)]
pub(super) struct Picking {
    caller: Weak<Process>,
    wanted: Wanted,
    /// The user has chosen.
    is_over: Arc<AtomicBool>,
}

/// Shows the panel for `process`, as a record in its memory says. Answers the number of the program that
/// shows it.
pub(super) fn begin(process: &Arc<Process>, request: u64, request_len: u64) -> Result<u64, Error> {
    // Nothing from an earlier call is to be taken for the reason of this one.
    process.set_detail(format_args!(""));
    let mut bytes = [0; size_of::<PickRequest>()];
    if request_len != bytes.len() as u64 {
        return Err(Error::BadArgument);
    }
    copy_in(process, request, &mut bytes)?;
    let request: PickRequest = duffos_abi::from_bytes(&bytes).ok_or(Error::BadArgument)?;
    let (wanted, word) = match request.flags {
        0 => (Wanted::File, "open"),
        pick::SAVE => (Wanted::Name, "save"),
        pick::FOLDER => (Wanted::Folder, "folder"),
        _ => return Err(Error::BadArgument),
    };
    let folder = match request.folder_len {
        0 => String::from(FIRST_FOLDER),
        length => String::from(Named::from(&process.folder(), &text_in(process, request.folder, length.into())?)?.shown()),
    };
    if folder.contains('\0') {
        return Err(Error::InvalidName);
    }
    let name = text_in(process, request.name, request.name_len.into())?;
    // Only a name is offered. With a way in it ("letter.txt      /../diary.txt") the user could give another file than
    // the one that he sees.
    let name: String = name.rsplit(path::SEPARATOR).next().unwrap_or_default().chars().filter(|character| !character.is_control()).collect();
    // A program without a window can ask as well. The background of the screen has no window in front of it.
    let window = match process.windows.named(request.window.into()) {
        Err(Error::NoWindow) if request.window == 0 => None,
        window => Some(window?).map(|window| window.group()).filter(|window| *window != BACKDROP_ID),
    };
    let mut arguments: Vec<u8> = Vec::new();
    for word in [PICK, word, process.name(), &folder, &name] {
        arguments.extend_from_slice(word.as_bytes());
        arguments.push(0);
    }
    let program = programs::of_the_system(CHOOSER).ok_or(Error::NotFound)?;
    let _turn = process.turn_at_long_data()?;
    let shows_one = |child: &super::Child| child.process.picks_for.is_some() && child.ended().is_none();
    if process.children.lock().held.iter().any(shows_one) {
        return Err(Error::Busy);
    }
    let picking = Picking { caller: Arc::downgrade(process), wanted, is_over: Arc::default() };
    let size = windows::in_room(PANEL).ok_or(Error::NoMemory)?;
    hold(process, || start::start_chooser(program.file, &arguments, &folder, &picking, size, window))
}

/// The user has chosen: `process` is the program that shows the panel, and says what. An error says why the one
/// who has asked cannot have that. The panel is still there then, and shows it.
pub(super) fn chosen(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    process.set_detail(format_args!(""));
    let (Some(picking), Some(output)) = (&process.picks_for, &process.output) else {
        return Err(Error::NotAllowed);
    };
    let named = path_in(process, path, path_len)?;
    let caller = picking.caller.upgrade().filter(|caller| caller.ended().is_none()).ok_or(Error::Ended)?;
    if picking.is_over.swap(true, Ordering::AcqRel) {
        return Err(Error::NotAllowed);
    }
    if let Err(error) = files::choose(&caller, process, &named, picking.wanted) {
        picking.is_over.store(false, Ordering::Release);
        return Err(error);
    }
    let path = named.shown().as_bytes();
    let written = handles::pipe_write(process, output, path, time::ticks(), FOREVER);
    if written == path.len() { Ok(0) } else { Err(Error::Interrupted) }
}
