//! Signing in, the lock, and signing out.
//!
//! One user is signed in at a time. "Change user" signs him out and lets the next one in: the
//! windows, the clipboard, the settings and the folders are always those of one.
//!
//! Before anybody is in, and while the computer is locked, there is the panel of the guard
//! and nothing else ([`crate::gui::desktop::guard`]). A task of its own looks at what is typed
//! there ([`judge`]). Signing out ends programs and cleans up after them, so the kernel's own
//! task does it ([`serve`]), as it does for a shutdown. It also closes the encrypted volumes that
//! somebody has typed a password for ([`volumes::lock_all`]); the lock closes nothing.

use core::sync::atomic::{AtomicBool, Ordering};

use duffos_desk::notices::Kind as Notice;
use duffos_fs::path;
use duffos_guard::panel::{Answer, PanelUser, Question, Verdict};
use duffos_guard::users::{Kind, User};
use duffos_guard::view::{KEPT_REGISTRY, View, home_of, kept_of};
use duffos_lang::{tf, tr};
use duffos_registry::Value;
use duffos_registry::system::security::LAST_USER;

use super::{CHANGE, Checked, STATE, Session, all, check, count, finish, is_password_of, leave, session, set_session, set_users, signed_in};
use crate::apps::{self, Purpose};
use crate::gui::desktop::{self, Notification, guard};
use crate::klog::{log_info, log_ok, log_warn};
use crate::start::storage::prepare_folders;
use crate::task::{self, TaskId};
use crate::{clipboard, disklock, first_start, installer, lang, power, registry, settings, time, user, volumes};

/// The user is to be signed out. Taken back when that is done, or when he goes on working.
static SIGN_OUT: AtomicBool = AtomicBool::new(false);

/// What is to be asked before anybody uses the computer. For the start of the desktop: there
/// is nothing to ask without accounts, and nobody but one user without a password needs to be.
///
/// Whoever has unlocked the disk with his own password is known by it and need not type it once
/// more.
pub fn begin() -> Option<Question> {
    let unlocked_by = disklock::take_user();
    if session() != Session::SignedOut {
        return None;
    }
    let unlocked_by = unlocked_by.filter(|(number, typed)| is_password_of(*number, typed)).map(|(number, _)| number);
    let (users, _) = all();
    for (number, delay) in STATE.lock().delays.iter() {
        guard::wait(*number, delay.until_ms());
    }
    if let Some(user) = users.signs_in_by_himself() {
        enter(user.number);
        return None;
    }
    if unlocked_by.is_some_and(enter) {
        return None;
    }
    Some(question())
}

/// What the panel asks that hides everything else, as things are.
fn question() -> Question {
    match signed_in() {
        Some(user) => Question::Unlock { user: PanelUser::from(&user) },
        // Nobody knows who the users are.
        None if STATE.lock().users.is_none() => Question::users_damaged(),
        None => {
            let last = match registry::read(LAST_USER) {
                Ok(Some(Value::Number(number))) => u16::try_from(number).ok(),
                _ => None,
            };
            Question::sign_in(&all().0, last)
        }
    }
}

/// Looks at what was answered on the panel that hides everything else.
pub fn judge(answer: &Answer) -> Verdict {
    let verdict = judge_user(answer);
    if session() == Session::NoUsers {
        // The last user went while the screen was locked, or just now. There is nobody any more
        // whose password it could be, and nobody to be kept out.
        return Verdict::Taken;
    }
    verdict
}

fn judge_user(answer: &Answer) -> Verdict {
    match answer {
        Answer::Password { user, text } => match check(*user, text) {
            Checked::Right if let_in(*user) => Verdict::Taken,
            Checked::Right => Verdict::Ask(question()),
            Checked::Wrong { until_ms } => Verdict::Wrong { until_ms },
            Checked::Unknown(why) => Verdict::Say(why),
        },
        Answer::OtherUser => match apps::with_unsaved_work() {
            Some(program) => Verdict::Unsaved(program),
            None => {
                request_sign_out();
                while SIGN_OUT.load(Ordering::Acquire) && !power::is_requested() {
                    task::sleep_ms(time::MS_PER_TICK);
                }
                Verdict::Ask(question())
            }
        },
        // Restarting and shutting down the desktop does by itself, and nothing else can be
        // answered.
        _ => Verdict::Ask(question()),
    }
}

/// The right password of this user was typed. Returns whether that is of any use: while
/// somebody is signed in only he gets in.
fn let_in(number: u16) -> bool {
    match session() {
        Session::SignedIn(own) if own == number => {
            log_info!("Unlocked the screen");
            true
        }
        Session::SignedOut => enter(number),
        _ => false,
    }
}

/// Lets a user in: his folders are there, his settings hold, and his desktop shows.
fn enter(number: u16) -> bool {
    let Some(user) = all().0.get(number).cloned() else {
        return false;
    };
    let view = View::of_user(number, &user.folder);
    {
        let _change = CHANGE.lock();
        if STATE.lock().is_unfinished {
            let (mut users, _) = all();
            let is_unfinished = !finish(&mut users);
            set_users(users);
            STATE.lock().is_unfinished = is_unfinished;
        }
        // A folder that is made now would take the place of the one that is to move there.
        if !all().0.is_moving() {
            prepare_folders(&view);
        }
    }
    registry::load_user(&path::join(&kept_of(number), KEPT_REGISTRY));
    installer::recover();
    let is_running = desktop::is_showing();
    if is_running {
        lang::refresh();
    }
    // Where to begin the next time. It is of no use to anybody whether that can be kept.
    let _ = registry::write(LAST_USER, Value::Number(number.into()));
    set_session(Session::SignedIn(number), view);
    let kind = match user.kind {
        Kind::Administrator => "administrator",
        Kind::Standard => "standard user",
    };
    log_ok!("Signed in {} ({kind}; home {})", user.name, home_of(&user.folder));
    if is_running {
        first_start::greet();
    }
    true
}

/// Locks the computer: whoever is signed in has to say so again. Returns `false` if nobody is,
/// or if there is no memory for the lock. Any task may call this, that of the desktop as well.
pub fn lock() -> bool {
    let Some(user) = signed_in() else {
        return false;
    };
    if guard::is_locked() {
        return true;
    }
    let is_locked = guard::stand("lock", Question::Unlock { user: PanelUser::from(&user) }, judge);
    if is_locked {
        log_info!("Locked the screen");
    } else {
        log_warn!("Locking the screen — there is no memory for it");
    }
    is_locked
}

/// Has the user signed out by the kernel's own task. A program that has something which is not
/// saved asks him first.
pub fn request_sign_out() {
    SIGN_OUT.store(true, Ordering::Release);
    task::wake(TaskId::KERNEL);
}

/// Does what was asked for. For the kernel's own task.
pub fn serve() {
    if SIGN_OUT.load(Ordering::Acquire) {
        if let Session::SignedIn(number) = session()
            && let Some(user) = signed_in()
        {
            sign_out(number, &user);
        }
        SIGN_OUT.store(false, Ordering::Release);
    }
    // Nobody is in, and nobody is asked: whoever was to look at the panel had no memory for it.
    if session() == Session::SignedOut && desktop::is_showing() && !guard::is_locked() {
        guard::stand("sign-in", question(), judge);
    }
}

/// Ends everything that the user has, and has the next one asked who he is.
fn sign_out(number: u16, user: &User) {
    // Behind a lock nobody can be asked anything, and what stands there is not taken back.
    if !guard::is_locked() {
        guard::withdraw_questions();
    }
    if !apps::close_unsaved(Purpose::SignOut, &power::is_urgent) || !leave(number) {
        return;
    }
    let ended = user::running();
    apps::end_session();
    let left = user::end_session();
    if left != 0 {
        // They run no code of their own any more, whatever holds them up in the kernel.
        log_warn!("Signing out — {} still busy", count(left, "program is", "programs are"));
    }
    let still_open = volumes::lock_all();
    clipboard::take();
    // Whoever was asked what to do with his work may have changed the layout of the keyboard to
    // type the name of a file, and made it softer. That is his, and not to be a setting of the
    // computer.
    settings::keep_layout();
    settings::keep_sound(true);
    desktop::keep_answer();
    desktop::forget_the_user();
    registry::unload_user();
    set_session(Session::SignedOut, View::of_nobody());
    lang::refresh();
    // For the one who comes next, who may not be the one who has typed the password.
    for name in still_open {
        desktop::notify_as(Notice::Problem, Notification {
            title: &tf!("{name} is encrypted and still open", name = name),
            text: tr("Whoever uses this computer can read it. Shut the computer down to close it."),
        });
    }
    log_ok!("Signed out {} ({} ended)", user.name, count(ended, "program", "programs"));
}
