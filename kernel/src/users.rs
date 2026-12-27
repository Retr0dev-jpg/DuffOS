//! Who uses this computer: the list of the users, who of them is signed in, and whose
//! files are `/Home`.
//!
//! What a list of users is, how it is kept on the disk and what follows from a change to
//! it is in `duffos_guard` ([`duffos_guard::users`], [`duffos_guard::homes`]), where it is
//! tested without a disk. Here is what the system does with it:
//!
//! * [`load`] reads it at the start, and does what a power cut left undone.
//! * Signing in, the lock and signing out are in [`session`].
//! * Users who come, go and change are in [`change`].
//! * [`check`] looks at a password, and says how long somebody has to wait who does not
//!   know it.
//!
//! # Without accounts
//!
//! A computer has none until somebody makes the first user, and none again when the last
//! one goes. Then there is no list, nobody is asked for anything, and every file is where
//! it always was.
//!
//! # Paths
//!
//! Programs know the home folder of the user as `/Home`, whoever that is, and so does all
//! of the kernel that starts programs and shows their files. Where that is on the disk the
//! [`View`] says ([`view`]). Whoever takes such a path to the file system goes through
//! [`with_view`] or [`on_disk`]: while somebody becomes the first user, or the last one
//! goes, the folder moves, and a file that is not there at that moment may be there in the
//! next one.
//!
//! # Locks
//!
//! `users-change` is held by whoever changes the list, also while that goes to the disk and
//! files are moved. `users-files` is held by whoever makes or clears away the folders of users,
//! and taken before the other: the files of somebody who goes can be very many, and while they are
//! deleted the list can be changed all the same. Whoever types a wrong password then waits for
//! nobody. `users` is held for a moment only, and nothing is taken meanwhile.

pub mod change;
pub mod session;
mod volume;

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_fs::FsError;
use duffos_guard::delay::Delay;
use duffos_guard::homes::{self, Did};
use duffos_guard::panel::Secret;
use duffos_guard::users::{Kind, User, UserError, Users};
use duffos_guard::view::{HOME, View};
use duffos_kcore::settings::Language;
use duffos_lang::tr;

use crate::klog::{log_fail, log_ok, log_warn};
use crate::sync::{Mutex, SpinLock};
use crate::{lang, mm, password, task, time};
use volume::StepByStep;
pub use volume::changed;
#[cfg(feature = "crash-test")]
pub use volume::test_hooks;

/// Who uses the computer at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    /// Whoever sits before it: there are no accounts.
    NoUsers,
    /// Nobody. No program runs.
    SignedOut,
    /// The user with this number.
    SignedIn(u16),
    /// The user with this number, who is on his way out: no more programs are started.
    Leaving(u16),
}

struct State {
    /// The users. `None` if their list cannot be read: then nobody is let in.
    users: Option<Users>,
    session: Session,
    /// How long each has to wait who has typed wrong passwords.
    delays: Vec<(u16, Delay)>,
    /// What follows from the list on the disk is not all done, because the disk failed.
    /// Whoever makes a home folder now may take the place of the one that is to move there.
    is_unfinished: bool,
}

/// Before the list was read there are no accounts: what runs then are the tests that the
/// system does of itself.
static STATE: Mutex<State> =
    Mutex::new("users", State { users: None, session: Session::NoUsers, delays: Vec::new(), is_unfinished: false });
/// Held by whoever makes or clears away the folders of users: one after the other.
static FILES: Mutex<()> = Mutex::new("users-files", ());
/// Held by whoever changes the list.
static CHANGE: Mutex<()> = Mutex::new("users-change", ());
/// Held by whoever looks at a password: one after the other, or somebody could try many at
/// once and wait but once.
static CHECK: Mutex<()> = Mutex::new("users-check", ());
/// Whose files are shown. `None` is the same as without accounts.
static VIEW: SpinLock<Option<Arc<View>>> = SpinLock::new("users-view", None);
/// Counts the moments at which the home folder began to move and those at which it was
/// there: odd while it is on its way. It becomes odd with [`STATE`] held.
static MOVES: AtomicU64 = AtomicU64::new(0);
/// How many users have signed out since the start.
static SIGNED_OUT: AtomicU64 = AtomicU64::new(0);

/// Whose files are shown at this moment.
pub fn view() -> Arc<View> {
    let view = VIEW.lock().clone();
    view.unwrap_or_else(|| Arc::new(View::without_accounts()))
}

/// Does something with files whose places the view says. If one is not there and the home
/// folder moves meanwhile, it is done again when that is over. `stop` says that nobody waits
/// for it any more.
pub fn with_view<T>(stop: &dyn Fn() -> bool, mut what: impl FnMut(&View) -> Result<T, FsError>) -> Result<T, FsError> {
    loop {
        let before = MOVES.load(Ordering::Acquire);
        let result = what(&view());
        let is_missing = matches!(result, Err(FsError::NotFound | FsError::NotAFolder));
        if !is_missing || (before.is_multiple_of(2) && MOVES.load(Ordering::Acquire) == before) {
            return result;
        }
        while MOVES.load(Ordering::Acquire) % 2 == 1 {
            if stop() {
                return result;
            }
            task::sleep_ms(time::MS_PER_TICK);
        }
    }
}

/// Does something with the file that is shown as `shown`.
pub fn on_disk<T>(shown: &str, mut what: impl FnMut(&str) -> Result<T, FsError>) -> Result<T, FsError> {
    with_view(&|| false, |view| what(&view.to_disk(shown)))
}

/// Whether this computer has users.
pub fn has_accounts() -> bool {
    VIEW.lock().as_ref().is_some_and(|view| view.has_accounts())
}

/// Who uses the computer at the moment.
pub fn session() -> Session {
    STATE.lock().session
}

/// Whether a program may be started: not when nobody is signed in, whose it would be.
pub fn programs_may_run() -> bool {
    matches!(session(), Session::NoUsers | Session::SignedIn(_))
}

/// The time in which one user after the other sits before the computer, until he signs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sitting(u64);

impl Sitting {
    /// The one of this moment.
    pub fn now() -> Self {
        Self(SIGNED_OUT.load(Ordering::Acquire))
    }

    /// Whether a program may be started that somebody has asked for in this sitting. It takes
    /// a while to read one from a disk: by then he may have gone, and somebody else be there,
    /// whose program it is not.
    pub fn goes_on(self) -> bool {
        programs_may_run() && Self::now() == self
    }
}

/// What a file is called in the log, by its path as it is shown. Everybody can read the log, and
/// the names of the files of a user are his own affair.
pub fn in_log(path: &str) -> &str {
    if view().is_private(path) { "a file of a user" } else { path }
}

/// The user who is signed in.
pub fn signed_in() -> Option<User> {
    let state = STATE.lock();
    match state.session {
        Session::SignedIn(number) | Session::Leaving(number) => state.users.as_ref()?.get(number).cloned(),
        _ => None,
    }
}

/// Whether there is a user with this number who is an administrator.
pub fn is_administrator(number: u16) -> bool {
    let state = STATE.lock();
    state.users.as_ref().and_then(|users| users.get(number)).is_some_and(|user| user.kind == Kind::Administrator)
}

/// The users there are, and the number of the one who is signed in.
pub fn all() -> (Users, Option<u16>) {
    let state = STATE.lock();
    let number = match state.session {
        Session::SignedIn(number) | Session::Leaving(number) => Some(number),
        _ => None,
    };
    (state.users.clone().unwrap_or_default(), number)
}

/// Another list is the one that counts.
fn set_users(users: Users) {
    // What it takes to look at any of their passwords is not to go to programs.
    let kept: Vec<&str> = users.iter().filter_map(|user| user.password.hash()).collect();
    mm::user::keep_for_passwords(if kept.is_empty() { 0 } else { password::memory_for(kept.into_iter()) });
    STATE.lock().users = Some(users);
}

/// The user with this number is on his way out: from now on no program is started. Returns
/// `false` if he is not the one who is in, or not any more. While the files are on their way
/// from the last user to the computer this waits, because then there will be nobody to sign out.
fn leave(number: u16) -> bool {
    loop {
        {
            let mut state = STATE.lock();
            if state.session != Session::SignedIn(number) {
                return false;
            }
            if MOVES.load(Ordering::Acquire).is_multiple_of(2) {
                state.session = Session::Leaving(number);
                SIGNED_OUT.fetch_add(1, Ordering::AcqRel);
                return true;
            }
        }
        task::sleep_ms(time::MS_PER_TICK);
    }
}

/// Somebody else uses the computer from now on, and these files are shown.
fn set_session(session: Session, view: View) {
    let view = Arc::new(view);
    STATE.lock().session = session;
    *VIEW.lock() = Some(view);
}

/// So many of something, in words.
pub fn count(number: usize, one: &str, more: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { more })
}

/// Reads the list of the users, and does what a power cut has left undone of a change to
/// it. Called once at the start, as soon as there are files and before any folder is made.
/// `language` is that of the computer.
pub fn load(language: Language) {
    let loaded = homes::load(&mut StepByStep);
    if let Some(trouble) = &loaded.trouble {
        log_warn!("Users — {trouble}");
    }
    let Some(mut users) = loaded.users else {
        log_fail!("Loading users — nobody knows who uses this computer, so nobody is let in");
        set_session(Session::SignedOut, View::of_nobody());
        return;
    };
    if loaded.save
        && let Err(error) = homes::save(&mut StepByStep, &users)
    {
        log_warn!("Users — their list cannot be written ({error}); one of its copies is not good");
    }
    if users.going().next().is_some() {
        // The files of somebody who goes may get a folder with a name in words, and nobody has read
        // the texts yet.
        lang::before_the_desktop(language);
    }
    let is_unfinished = !finish(&mut users);
    let now = time::uptime_ms();
    {
        let mut state = STATE.lock();
        state.is_unfinished = is_unfinished;
        state.delays = users.iter().map(|user| (user.number, Delay::kept(user.wrong, now))).collect();
    }
    if users.is_empty() {
        log_ok!("Loaded users (none: this computer is used without accounts)");
        set_users(users);
        return;
    }
    log_ok!(
        "Loaded users ({}, {})",
        count(users.len(), "user", "users"),
        count(users.administrators().count(), "administrator", "administrators")
    );
    set_users(users);
    set_session(Session::SignedOut, View::of_nobody());
}

/// Does on the disk what follows from the list, for whoever holds [`FILES`] and [`CHANGE`]. Returns
/// whether all of it is done.
fn finish(users: &mut Users) -> bool {
    let done = homes::finish(&mut StepByStep, users, tell);
    if let Err(error) = done {
        tell_unfinished(error);
    }
    done.is_ok()
}

/// Clears away what somebody has left who is no user any more, and takes him out of the list. For
/// whoever holds [`FILES`] and not [`CHANGE`], which others may need while that takes.
fn clear_away(number: u16) {
    let (users, _) = all();
    let Some(user) = users.going().find(|user| user.number == number) else {
        return;
    };
    let cleared = homes::take_files(&mut StepByStep, &users, user).and_then(|did| {
        let _change = CHANGE.lock();
        let (mut users, _) = all();
        homes::forget(&mut StepByStep, &mut users, number)?;
        set_users(users);
        Ok(did)
    });
    match cleared {
        Ok(did) => tell(did),
        // What cannot be done now the next start does.
        Err(error) => tell_unfinished(error),
    }
}

/// Says in the log what was done with the files of a user.
fn tell(did: Did) {
    match did {
        Did::Moved { home, .. } => log_ok!("Moved the home folder to its user ({HOME} to {home})"),
        Did::Removed { name, kept: Some(folder) } => log_ok!("Moved the files of {name}, who is no user any more (to {folder})"),
        Did::Removed { name, kept: None } => log_ok!("Deleted the files of {name}, who is no user any more"),
        Did::WithoutAccounts { name, home } => {
            log_ok!("Moved the home folder of {name} back (to {home}): this computer is used without accounts");
        }
    }
}

fn tell_unfinished(error: FsError) {
    log_warn!("Users — not all files of the users are in their places ({error}); the next start goes on from there");
}

/// What came of looking at a password.
pub enum Checked {
    Right,
    /// It is wrong, or it is too early for another one after one that was.
    Wrong {
        until_ms: u64,
    },
    /// Nobody can say. The text says why, in the language in use.
    Unknown(String),
}

/// Whether this, which has opened the disk, is the password of the user with this number as well.
/// Nobody has typed it for him, so it is no wrong one if it is not. If it is, the wrong ones there
/// were before it are over, as when he types it here.
fn is_password_of(number: u16, typed: &Secret) -> bool {
    let user = STATE.lock().users.as_ref().and_then(|users| users.get(number)).cloned();
    let kept = user.as_ref().and_then(|user| user.password.hash());
    let is_his = kept.is_some_and(|kept| password::check(typed, kept).unwrap_or(false));
    if is_his && STATE.lock().delays.iter().any(|(whose, delay)| *whose == number && delay.count() != 0) {
        count_wrong(number, Delay::default());
    }
    is_his
}

/// Whether `typed` is the password of the user with this number. A wrong one is counted, also
/// on the disk, before anybody is told: whoever switches the computer off then has to wait
/// all the same.
pub fn check(number: u16, typed: &Secret) -> Checked {
    let _one_at_a_time = CHECK.lock();
    let (user, delay) = {
        let state = STATE.lock();
        let user = state.users.as_ref().and_then(|users| users.get(number)).cloned();
        (user, state.delays.iter().find(|(whose, _)| *whose == number).map(|(_, delay)| *delay).unwrap_or_default())
    };
    let Some(user) = user else {
        return Checked::Unknown(String::from(tr(UserError::NoSuchUser.words())));
    };
    let Some(kept) = user.password.hash() else {
        return Checked::Right;
    };
    if delay.until_ms() > time::uptime_ms() {
        return Checked::Wrong { until_ms: delay.until_ms() };
    }
    match password::check(typed, kept) {
        Err(trouble) => Checked::Unknown(String::from(tr(trouble.words()))),
        Ok(true) => {
            if delay.count() != 0 {
                count_wrong(number, Delay::default());
            }
            Checked::Right
        }
        Ok(false) => {
            let mut delay = delay;
            delay.wrong(time::uptime_ms());
            count_wrong(number, delay);
            log_warn!("Signing in — wrong password for {} ({} in a row)", user.name, delay.count());
            // It may have taken a moment to write that down.
            Checked::Wrong { until_ms: Delay::kept(delay.count(), time::uptime_ms()).until_ms().max(delay.until_ms()) }
        }
    }
}

/// Keeps how many wrong passwords a user has typed in a row.
fn count_wrong(number: u16, delay: Delay) {
    set_delay(number, delay);
    let _change = CHANGE.lock();
    let (mut users, _) = all();
    let kept = homes::change(&mut StepByStep, &mut users, |users| users.set_wrong(number, delay.count()));
    // Whoever is no user any more has nothing to wait for.
    if kept.is_ok() {
        set_users(users);
    } else {
        log_warn!("Users — how many wrong passwords were typed cannot be kept over a restart");
    }
}

fn set_delay(number: u16, delay: Delay) {
    let mut state = STATE.lock();
    state.delays.retain(|(whose, _)| *whose != number);
    state.delays.push((number, delay));
}

/// The line of the log about the end.
pub fn stop() {
    let (users, signed_in) = all();
    if let Some(user) = signed_in.and_then(|number| users.get(number)) {
        log_ok!("Signed out {} (the system is shutting down)", user.name);
    }
    match users.len() {
        0 => log_ok!("Stopped users (none)"),
        number => log_ok!("Stopped users ({})", count(number, "user", "users")),
    }
}
