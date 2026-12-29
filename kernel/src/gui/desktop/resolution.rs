//! Another size for the screen while the desktop runs.
//!
//! Whoever changes the size may see nothing any more: the window that shows the picture can
//! be too small for it. So the size is tried first ([`try_size`]). The panel of the system asks whether it
//! stays, and without an answer the screen is what it was before.
//!
//! The desktop's own task does the change, between two pictures: nobody else draws on the
//! screen. First there is memory for a picture of the new size, and only then the display
//! adapter is told. After that everything that hangs on the size is laid out for the new
//! one: the windows with a place in their place, the others where they can be taken hold of, the
//! background, the notices, the panel, and the pointer. The menus and what is dragged are let go of
//! before. When the old size comes back, every window that nobody has moved since goes back to where it was.
//! The memory of the old picture is kept until then, so that the way back needs none.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_gfx::scene::BackBuffer;
use duffos_guard::panel::{Answer, Question, Verdict};
use duffos_kcore::display::{Size, Trouble};
use duffos_kcore::places::{self, Place};
use duffos_lang::tr;

use super::mouse::KEEP_VISIBLE;
use super::{Command, Desktop, TITLE_HEIGHT, desktop_task, guard, notice, post};
use crate::drivers::{framebuffer, screen};
use crate::gui::canvas::Rect;
use crate::gui::theme;
use crate::mm::keeper;
use crate::mm::memmap::PAGE_SIZE;
use crate::room;
use crate::sync::{Mutex, Signal};
use crate::time;

/// So long somebody can say that the new size stays.
const TRIAL_MS: u64 = 15_000;
/// How often the one who waits for the desktop looks whether there still is one.
const LOOK_MS: u64 = 100;

/// Why the screen has the size it had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchanged {
    /// Another size is being tried, the screen is locked, or there is no desktop.
    NotNow,
    /// There is no memory for a picture of that size.
    NoMemory,
    /// The display adapter did not do it.
    Adapter(Trouble),
}

/// What the desktop is to do about the size.
#[derive(Clone, Copy)]
enum Wish {
    /// Give the screen this size, for now.
    Try(Size),
    /// The size stays.
    Keep,
    /// The size before is to come back.
    GoBack,
}

/// A wish on its way to the desktop, and what came of it.
pub struct Order {
    wish: Wish,
    outcome: Mutex<Option<Result<(), Unchanged>>>,
    done: Signal,
}

/// How a window stood before the size was changed, and how the change left it.
struct Stood {
    window: u32,
    before: Stand,
    after: Stand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stand {
    frame: Rect,
    place: Option<Place>,
    restore: Rect,
}

/// What comes back with the old size.
pub(super) struct Old {
    size: Size,
    back: BackBuffer,
    windows: Vec<Stood>,
}

/// Whether a size is being tried. There is one at a time.
static IS_TRIED: AtomicBool = AtomicBool::new(false);

struct Trial;

impl Trial {
    fn begin() -> Option<Self> {
        (!IS_TRIED.swap(true, Ordering::AcqRel)).then_some(Self)
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        IS_TRIED.store(false, Ordering::Release);
    }
}

/// Has the desktop do something about the size, and waits until it is done.
fn order(wish: Wish) -> Result<(), Unchanged> {
    let order = Arc::new(Order { wish, outcome: Mutex::new("screen-order", None), done: Signal::new() });
    post(Command::Resolution(order.clone()));
    loop {
        order.done.wait(LOOK_MS);
        if let Some(outcome) = *order.outcome.lock() {
            return outcome;
        }
        if desktop_task().is_none() {
            return Err(Unchanged::NotNow);
        }
    }
}

/// Gives the screen another size and asks the user whether it stays. `Ok(false)` if it does not: he
/// has said so or nothing at all, the screen was locked meanwhile, the system is
/// shutting down, or `stop` says that whoever wanted it has gone. The screen is what it was
/// before then.
///
/// Blocks the calling task, which cannot be that of the desktop.
pub fn try_size(size: Size, stop: &dyn Fn() -> bool) -> Result<bool, Unchanged> {
    let _trial = Trial::begin().ok_or(Unchanged::NotNow)?;
    if guard::is_locked() || desktop_task().is_none() {
        return Err(Unchanged::NotNow);
    }
    order(Wish::Try(size))?;
    let question = Question::ScreenSize { size, until_ms: time::uptime_ms() + TRIAL_MS };
    let stays = guard::ask(question, stop, |_| Verdict::Taken) == Answer::Yes;
    let done = order(if stays { Wish::Keep } else { Wish::GoBack });
    // If the desktop has ended meanwhile, the computer is about to be switched off.
    Ok(stays && done.is_ok())
}

impl Desktop {
    /// Does what somebody waits for in [`order`].
    pub(super) fn follow_order(&mut self, order: &Order) {
        let outcome = match order.wish {
            Wish::Try(size) => self.try_resolution(size),
            Wish::Keep => {
                self.old_size = None;
                Ok(())
            }
            Wish::GoBack => match self.old_size.take() {
                Some(old) => self.go_back(old),
                None => Ok(()),
            },
        };
        *order.outcome.lock() = Some(outcome);
        order.done.raise();
    }

    fn try_resolution(&mut self, size: Size) -> Result<(), Unchanged> {
        let no_memory = || {
            notice(tr("There is not enough memory to give the screen this size."));
            Unchanged::NoMemory
        };
        let mut windows = room::list(self.windows.len()).map_err(|_| no_memory())?;
        let plain = theme::backdrop(self.settings.backdrop).to_native();
        // No program is to go for a larger picture.
        let aside = keeper::set_aside((size.area() * 4).div_ceil(PAGE_SIZE) as usize).ok_or_else(no_memory)?;
        let back = BackBuffer::new(size.width as usize, size.height as usize, plain).ok_or_else(no_memory)?;
        drop(aside);

        let before = Size::new(self.fb.width as u32, self.fb.height as u32);
        let old_work = self.work();
        let back = self.set_resolution(size, back)?;
        for index in 0..self.windows.len() {
            windows.push(self.carry_window(index, old_work, &[]));
        }
        self.show_all_anew();
        self.old_size = Some(Old { size: before, back, windows });
        Ok(())
    }

    fn go_back(&mut self, old: Old) -> Result<(), Unchanged> {
        let new_work = self.work();
        self.set_resolution(old.size, old.back)?;
        for index in 0..self.windows.len() {
            self.carry_window(index, new_work, &old.windows);
        }
        self.show_all_anew();
        Ok(())
    }

    /// Gives the screen another size, with this memory for its picture. The answer is the memory that the
    /// picture had until now.
    fn set_resolution(&mut self, size: Size, back: BackBuffer) -> Result<BackBuffer, Unchanged> {
        self.make_way();
        let changed = screen::set(size);
        if let Some(fb) = framebuffer::info() {
            self.fb = fb;
        }
        if let Err(trouble) = changed {
            // The adapter has lost the picture all the same.
            self.add_damage(self.screen());
            return Err(Unchanged::Adapter(trouble));
        }
        if self.guard.is_open() {
            self.back.wipe();
        }
        let all = self.screen();
        self.pointer = (self.pointer.0.min(all.right() - 1), self.pointer.1.min(all.bottom() - 1));
        mirror!("screen {size}, pointer at {} {}", self.pointer.0, self.pointer.1);
        Ok(core::mem::replace(&mut self.back, back))
    }

    /// The windows have their places: the rest follows, and all of it is painted.
    fn show_all_anew(&mut self) {
        self.rebuild_entries();
        self.uncover();
        self.refit_guard();
    }

    /// Puts the window at `index` where it belongs now that the part of the screen for windows is another one than `from`.
    fn carry_window(&mut self, index: usize, from: Rect, known: &[Stood]) -> Stood {
        let work = self.work();
        let window = self.windows[index].id();
        let before = self.stand_of(index);
        if self.windows[index].backdrop {
            // The program paints as much as there is; without memory for that the rest is plain.
            self.windows[index].window.resize(work.w as usize, work.h as usize);
            self.windows[index].frame = work;
        } else {
            let grip = (KEEP_VISIBLE, TITLE_HEIGHT);
            let carried = |frame| places::carried_over(frame, from, work, grip);
            let wanted = match known.iter().find(|stood| stood.window == window && stood.after == before) {
                Some(stood) => stood.before,
                None => Stand {
                    frame: match before.place {
                        _ if self.windows[index].is_whole => self.frame_around_screen(),
                        Some(place) => self.frame_in(index, place),
                        None => carried(before.frame),
                    },
                    place: before.place,
                    restore: carried(before.restore),
                },
            };
            // A window without memory for its place comes loose as it is.
            if !self.give_place(index, wanted.place, wanted.frame) {
                self.windows[index].is_whole = false;
                self.give_place(index, None, carried(before.frame));
            }
            self.windows[index].restore = wanted.restore;
            self.tell_frame(index);
        }
        Stood { window, before, after: self.stand_of(index) }
    }

    fn stand_of(&self, index: usize) -> Stand {
        let managed = &self.windows[index];
        Stand { frame: managed.frame, place: managed.place, restore: managed.restore }
    }
}
