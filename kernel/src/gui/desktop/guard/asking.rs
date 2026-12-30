//! Whoever has something to ask the user in the panel of the system.
//!
//! [`ask`] is for a question over what is on the screen, [`stand`] for the panel that
//! hides it, and [`run_alone`] for a question before there is a desktop. All of them
//! wait for an answer and hand it to `judge`, which looks at it (the password may be a
//! wrong one) and says what comes of it ([`Verdict`]): the question is over, or it is
//! asked again. `judge` runs in the task that asks, which may take its time: the panel
//! says "Checking..." meanwhile and takes no key.
//!
//! A panel that hides everything can be there from the first picture of the desktop on:
//! [`before_the_first_picture`] has it asked when there is no desktop yet, and [`Standing::look_after`] has
//! somebody look at the answers as soon as there is.

use duffos_guard::panel::{Answer, Question, Verdict};

use super::super::desktop_task;
use super::{ASKED, ASKERS, WAITING, news};
use crate::task;

pub use over_the_desktop::{ask, before_the_first_picture, reap, stand};
pub use before_the_desktop::run_alone;

/// A question that is asked. It goes when this does, however the one who asks comes
/// away from it.
struct Asking(u32);

impl Asking {
    /// Has the question asked. `None` if too many wait already.
    fn begin(question: Question) -> Option<Self> {
        let is_full = question.is_full();
        let number = WAITING.lock().ask(question)?;
        if is_full {
            // The size of the screen is asked for no more then.
            ASKERS.wake_all();
        }
        ASKED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        news();
        Some(Self(number))
    }

    /// Waits for the next answer. `None` if there will be none: the question was taken
    /// back, the desktop has ended, or `stop` says so.
    fn answer(&self, stop: &dyn Fn() -> bool) -> Option<Answer> {
        loop {
            ASKERS.enter();
            let (is_asked, answer) = {
                let mut waiting = WAITING.lock();
                (waiting.is_asked(self.0), waiting.take_answer(self.0))
            };
            let is_over = !is_asked || desktop_task().is_none() || stop();
            if answer.is_some() || is_over {
                ASKERS.leave();
                return answer;
            }
            task::wait();
        }
    }

    /// Goes on until an answer is taken, and returns that one. It is no if the question
    /// ends without one.
    fn converse(&self, stop: &dyn Fn() -> bool, mut judge: impl FnMut(&Answer) -> Verdict) -> Answer {
        while let Some(answer) = self.answer(stop) {
            match judge(&answer) {
                Verdict::Taken => return answer,
                verdict => WAITING.lock().judge(self.0, verdict),
            }
            news();
        }
        Answer::No
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        WAITING.lock().withdraw(self.0);
        news();
    }
}

mod over_the_desktop {
    use core::sync::atomic::{AtomicBool, Ordering};

    use super::super::is_locked;
    use super::{Answer, Asking, Question, Verdict, desktop_task};
    use crate::power;
    use crate::sync::Mutex;
    use crate::task::{self, Level, TaskId};

    /// How long the task that kept the last panel has for being over. It has nothing left to
    /// do.
    const KEEPER_TIMEOUT_MS: u64 = 1000;
    /// The task that looks after a panel which hides everything, until somebody has cleaned up
    /// after it.
    static KEEPER: Mutex<Option<TaskId>> = Mutex::new("lock-keeper", None);
    /// That task has nothing left to do. Taken back with [`KEEPER`] held.
    static IS_OVER: AtomicBool = AtomicBool::new(false);

    /// Asks the user something, and blocks the calling task until it is answered.
    ///
    /// The answer is no if nobody can be asked: too many questions wait, the system is
    /// shutting down, there is no desktop. It is no as well as soon as `stop` says so, and
    /// the question goes: a program that is ended does not leave its question behind.
    ///
    /// Not for the desktop's own task, which shows the panel and would wait for itself.
    pub fn ask(question: Question, stop: &dyn Fn() -> bool, judge: impl FnMut(&Answer) -> Verdict) -> Answer {
        let desktop = desktop_task();
        assert!(desktop != Some(task::current()), "the desktop cannot wait for an answer that it brings itself");
        if desktop.is_none() || power::is_requested() {
            return Answer::No;
        }
        match Asking::begin(question) {
            // A shutdown that was asked for in between may have looked already for what to
            // take back.
            Some(asking) if !power::is_requested() => asking.converse(stop, judge),
            _ => Answer::No,
        }
    }

    /// A panel that hides everything else, and whose answers nobody looks at yet.
    pub struct Standing(Asking);

    /// Has a question asked that hides everything else, before there is a desktop: its first
    /// picture is that of the panel.
    pub fn before_the_first_picture(question: Question) -> Option<Standing> {
        Asking::begin(question).map(Standing)
    }

    impl Standing {
        /// Has a task called `name` wait for the answers, until `judge` has taken one. There has
        /// to be a desktop by now. Returns `false`, and the panel goes, if there is no memory or
        /// no place for the task.
        pub fn look_after(self, name: &str, judge: impl FnMut(&Answer) -> Verdict + Send + 'static) -> bool {
            self.keep(&mut KEEPER.lock(), name, judge)
        }

        fn keep(
            self,
            keeper: &mut Option<TaskId>,
            name: &str,
            judge: impl FnMut(&Answer) -> Verdict + Send + 'static,
        ) -> bool {
            clean_up(keeper);
            // Looking at a password is work for the processor. The user waits for it, so it goes
            // before all programs, and the panel goes before it.
            let task = task::spawn_at(name, Level::Front, move || {
                self.0.converse(&|| false, judge);
                IS_OVER.store(true, Ordering::Release);
                task::wake_soon(TaskId::KERNEL);
            });
            *keeper = task.ok();
            keeper.is_some()
        }
    }

    /// Hides everything there is on the screen behind a question, until `judge` has taken an
    /// answer. It is hidden when this returns, for which nobody has to wait. Any task may call
    /// it, that of the desktop as well.
    ///
    /// Returns whether it is, by this question or by one that was there already. It is not if there
    /// is no memory or no place for the task that would look at the answers: nobody is to stand
    /// before a computer that can only be switched off.
    pub fn stand(name: &str, question: Question, judge: impl FnMut(&Answer) -> Verdict + Send + 'static) -> bool {
        let mut keeper = KEEPER.lock();
        if is_locked() {
            return true;
        }
        let standing = desktop_task().and_then(|_| before_the_first_picture(question));
        standing.is_some_and(|standing| standing.keep(&mut keeper, name, judge))
    }

    /// Waits for the end of the task that looked after a panel which has gone, and gives back
    /// what it had.
    fn clean_up(keeper: &mut Option<TaskId>) {
        if let Some(task) = keeper.take() {
            task::join(task, KEEPER_TIMEOUT_MS);
            IS_OVER.store(false, Ordering::Release);
        }
    }

    /// Cleans up after a panel that has its answer. For the kernel's own task, which is
    /// woken then.
    pub fn reap() {
        if IS_OVER.load(Ordering::Acquire) {
            let mut keeper = KEEPER.lock();
            // By now it may be the next one.
            if IS_OVER.load(Ordering::Acquire) {
                clean_up(&mut keeper);
            }
        }
    }
}

mod before_the_desktop {
    use super::super::super::{Desktop, STOP, is_showing, request_stop};
    use super::{Answer, Asking, Question, Verdict};
    use crate::drivers::framebuffer::FramebufferInfo;
    use crate::gui::console;
    use crate::klog::log_fail;
    use crate::proof::Waits;
    use crate::task::{self, Level};
    use crate::time::{self, Deadline};
    use core::sync::atomic::Ordering;

    /// How long the panel may take to come.
    const TIMEOUT_MS: u64 = 3000;

    /// Asks a question before there is a desktop, on a screen that shows nothing else, and
    /// gives the screen back to the log. The input must have been started.
    ///
    /// A desktop without windows shows the panel. Restarting and shutting down are answers
    /// here: nothing runs yet that would do it. The answer is no if nothing can be shown.
    pub fn run_alone(fb: FramebufferInfo, question: Question, mut judge: impl FnMut(&Answer) -> Verdict) -> Answer {
        let Some(mut desktop) = Desktop::new(fb) else {
            log_fail!("Guard — not enough memory for a copy of the screen");
            return Answer::No;
        };
        desktop.is_alone = true;
        // Before the desktop is there, so that its first picture is that of the panel.
        let Some(asking) = Asking::begin(question) else {
            return Answer::No;
        };
        console::release_screen();
        let answer = match task::spawn_at("desktop", Level::System, move || desktop.run()) {
            Ok(task) => {
                let deadline = Deadline::after_ms(TIMEOUT_MS);
                while !is_showing() && !deadline.expired() {
                    task::sleep_ms(time::MS_PER_TICK);
                }
                // What was typed is looked at here, and nobody is waited for meanwhile.
                let mut waits = Some(Waits::for_somebody());
                let answer = asking.converse(&|| false, |answer| {
                    waits = None;
                    let verdict = judge(answer);
                    waits = Some(Waits::for_somebody());
                    verdict
                });
                drop(waits);
                // The panel is the last thing it shows: it ends before the question goes. However
                // long that takes: nobody else may draw on the screen before.
                request_stop();
                task::join(task, u64::MAX);
                STOP.store(false, Ordering::Release);
                answer
            }
            Err(error) => {
                log_fail!("Guard — {error}");
                Answer::No
            }
        };
        console::take_screen();
        answer
    }
}
