//! The first start of a system that was installed: the guide (`welcome.app`) shows before the
//! desktop does.
//!
//! Install DuffOS leaves a wish in the registry of the new system
//! ([`duffos_registry::first_start`]), and as long as it is there every start opens the guide.
//! It has the screen to itself, with the taskbar: the icons of the desktop come when it has
//! ended, whatever the reason, so nothing that goes wrong in it leaves somebody without a
//! desktop. The guide itself takes the wish away, on its last page. If nothing is left to ask
//! before that, the wish goes without the guide.
//!
//! Who is asked: the one who sits there, if the computer has no accounts, and otherwise an
//! administrator, once he has signed in. What is asked concerns the whole computer, and
//! nobody else could answer it. In safe mode nobody is asked: there is something to be
//! repaired then.

use core::sync::atomic::{AtomicBool, Ordering};

use duffos_guard::users::Kind;
use duffos_registry::first_start::{self, FirstStart};
use duffos_registry::programs;

use crate::apps::{self, Place};
use crate::boot;
use crate::drivers::framebuffer;
use crate::gui::desktop;
use crate::klog::log_info;
use crate::user::Process;
use crate::{registry, users};

/// The guide was opened since the computer was switched on. Whoever has put it off is not
/// asked again before the next start.
static WAS_OPENED: AtomicBool = AtomicBool::new(false);
/// The guide is open, and the icons of the desktop wait for its end.
static IS_OPEN: AtomicBool = AtomicBool::new(false);

/// The size of the window of the guide, as far as there is room for it. It stands in the
/// middle of the screen, for there is nothing else on it.
const SIZE: (usize, usize) = (640, 440);

/// Whether the guide is to be opened for whoever is in now.
fn is_due() -> bool {
    if WAS_OPENED.load(Ordering::Acquire) || boot::safe_mode() {
        return false;
    }
    let Some(wish) = FirstStart::read(registry::read(first_start::KEY).ok().flatten().as_ref()) else {
        return false;
    };
    let user = users::signed_in();
    if wish.left(user.is_some()).is_none() {
        // The guide was put off, or the power has failed, behind the only question there was.
        // Where this cannot be written the next start finds the same out again.
        let _ = registry::remove(first_start::KEY);
        return false;
    }
    user.is_none_or(|user| user.kind == Kind::Administrator)
}

/// Where the window of the guide goes on a screen of this size.
fn place(width: usize, height: usize) -> Place {
    let (work_width, work_height) = desktop::work_area(width, height);
    let frame = desktop::frame_size(0, 0);
    let size = (SIZE.0.min(work_width.saturating_sub(frame.0)), SIZE.1.min(work_height.saturating_sub(frame.1)));
    let middle = |work: usize, size: usize, frame: usize| (work.saturating_sub(size + frame) / 2) as i32;
    let at = (middle(work_width, size.0, frame.0), middle(work_height, size.1, frame.1));
    Place { size: Some(size), at: Some(at), ..Place::default() }
}

/// Opens the guide if it is due. Returns whether it is open.
pub fn open_guide() -> bool {
    let Some(screen) = framebuffer::info().filter(|_| is_due()) else {
        return false;
    };
    WAS_OPENED.store(true, Ordering::Release);
    log_info!("DuffOS was installed on this computer, and has something to ask: the guide opens before the desktop does");
    // Before it is started: it may be over before the call comes back.
    IS_OPEN.store(true, Ordering::Release);
    let is_open = apps::launch_own_at(programs::WELCOME, None, place(screen.width, screen.height)).is_ok();
    if !is_open {
        IS_OPEN.store(false, Ordering::Release);
    }
    is_open
}

/// What shows for somebody who has just come in: the guide if it is due, and otherwise the
/// icons of the desktop, or Recovery in a start for that.
pub fn greet() {
    if !open_guide() {
        apps::start_first();
    }
}

/// A program has ended, by its file. Returns whether the icons of the desktop have waited for it.
pub fn has_ended(file: &str) -> bool {
    is_guide(file) && IS_OPEN.swap(false, Ordering::AcqRel)
}

fn is_guide(file: &str) -> bool {
    programs::of_the_system(programs::WELCOME).is_some_and(|guide| guide.file == file)
}

/// Whether somebody goes through the guide of the first start in this program. The one who makes
/// the first user there has typed the password of an administrator a moment ago: it is his, and
/// he is not asked for it again on the next page.
pub fn asks_in(process: &Process) -> bool {
    process.is_system() && is_guide(process.file()) && IS_OPEN.load(Ordering::Acquire)
}
