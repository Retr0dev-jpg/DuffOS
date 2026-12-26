//! What is carried from one window to another with the mouse.
//!
//! The desktop runs a drag ([`super::desktop`], by the rules of
//! `duffos_kcore::drag`). This is where the calls of the programs meet it:
//! a program hands over what is to be carried from its window, and the
//! program whose window the pointer is over reads it. To every other
//! program nothing is carried.

use alloc::string::String;
use alloc::vec::Vec;

use super::desktop;
use super::icons::Icon;
use crate::rights::files::HandedOn;
use crate::sync::Mutex;

/// Something that is carried.
pub struct Load {
    /// What it is: one of the kinds of `duffos_abi::drag`.
    pub kind: u64,
    /// The text, or the paths, each ended by a zero byte.
    pub bytes: Vec<u8>,
    /// Who has the files, if it is files.
    pub by: HandedOn,
    /// What the desktop shows of it beside the pointer.
    pub icon: Icon,
    pub label: String,
}

struct Carried {
    /// The window that holds the mouse by its left button: the only one a
    /// drag can begin in.
    holder: Option<u32>,
    /// What a program has handed over, and the window it is to be carried
    /// from, until the desktop takes it up.
    offered: Option<(u32, Load)>,
    /// What is carried, or was let go over a window.
    load: Option<Load>,
    /// The window whose program may read it.
    reader: Option<u32>,
    /// It was let go over that window.
    is_let_go: bool,
}

static CARRIED: Mutex<Carried> = Mutex::new(
    "carried",
    Carried {
        holder: None,
        offered: None,
        load: None,
        reader: None,
        is_let_go: false,
    },
);

/// The desktop says which window holds the mouse by its left button.
pub(super) fn set_holder(window: Option<u32>) {
    CARRIED.lock().holder = window;
}

/// The program of a window hands over something to be carried from there.
/// Returns `false`, and carries nothing, unless the user holds the left
/// button of the mouse down in that window and nothing else has been
/// handed over for this hold: a drag is begun by the user's hand, never by
/// a program alone.
pub fn offer(window: u32, load: Load) -> bool {
    {
        let mut carried = CARRIED.lock();
        if carried.holder != Some(window) || carried.offered.is_some() {
            return false;
        }
        carried.offered = Some((window, load));
    }
    desktop::post(desktop::Command::Carry(window));
    true
}

/// The desktop takes up what the program of `window` has handed over: it
/// is what is carried from now on, and nobody may read it yet. Returns
/// what the desktop shows of it.
pub(super) fn take_up(window: u32) -> Option<(Icon, String)> {
    let mut carried = CARRIED.lock();
    let (from, load) = carried.offered.take()?;
    if from != window {
        return None;
    }
    let shown = (load.icon, load.label.clone());
    carried.load = Some(load);
    carried.reader = None;
    carried.is_let_go = false;
    Some(shown)
}

/// The desktop says whose program may read what is carried: the window
/// the pointer is over, or the one it was let go over.
pub(super) fn set_reader(window: Option<u32>) {
    CARRIED.lock().reader = window;
}

/// The user has let go what is carried over the window whose program may read it.
pub(super) fn let_go() {
    CARRIED.lock().is_let_go = true;
}

/// The drag is over and no window was given what was carried, or the
/// window that was given it is gone.
pub(super) fn forget() {
    let mut carried = CARRIED.lock();
    carried.load = None;
    carried.reader = None;
}

/// What is carried, as far as the program of `window` may know: the pointer is over that window
/// with it, or it was let go there, which is what `read` is told besides.
pub fn read<R>(window: u32, read: impl FnOnce(&Load, bool) -> R) -> Option<R> {
    let carried = CARRIED.lock();
    if carried.reader != Some(window) {
        return None;
    }
    carried.load.as_ref().map(|load| read(load, carried.is_let_go))
}
