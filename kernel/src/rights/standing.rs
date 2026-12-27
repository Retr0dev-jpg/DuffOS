//! What stands behind a program while it runs: who it is, what the user has allowed it, and
//! who has started it.
//!
//! Every program has a [`Standing`] from the moment it is loaded. For most programs of the
//! system there is nothing in it: they stand under no permission. For any other one it says
//! what holds the program ([`Given`]): what it asks for in its note, and what of that the
//! user has allowed. All programs that run and are the same one ([`Identity`]) have one of
//! these together, so an answer to one of them is an answer to all, and at most one of them
//! asks at a time. What the user points at for one of them, a file, is that one's alone
//! ([`super::files`]).
//!
//! # What holds a program
//!
//! * What the user has said about it is in the registry (`duffos_guard::identity`). It is read
//!   again whenever something in the registry has changed, so what is taken away from a program
//!   is gone at the next thing it does.
//! * A program that comes with the system and lies outside its folder, as the samples do, is
//!   allowed what it asks for. The build has written down the sums of their files
//!   ([`VOUCHED`]), so it is about what is in a file, and not where that lies. Such a file
//!   with one byte changed is a program like any other.
//! * A program of the system that names what it needs in its note is held to that. There is no
//!   question about it.
//! * Whoever is started by a program that is held to something is held to the same, and to what
//!   holds itself. Otherwise a program could have another one do what it may not. The two
//!   helpers of the system are left out of this (`duffos_guard::rules::is_helper`): what they are
//!   told to do is looked at when they are started.
//!
//! # Questions
//!
//! The first time a program wants something that it asks for in its note, and that nobody has said
//! anything about, the user is asked for all of it at once ([`Standing::ask`]). The task of the
//! program waits for the answer in its system call. Only what the user has said himself is
//! kept. If nobody can be asked, that is no for an answer, and none that anybody remembers.
//!
//! A program cannot wear the user out with questions. It is asked about once, whatever the answer is. A
//! program could make other ones out of itself and start them; so all of them that come from
//! one start by the user have [`MOST_QUESTIONS`] together.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use duffos_fs::FsError;
use duffos_guard::asks::{Answered, Asks, Rights, WORDS, Word};
use duffos_guard::identity::{self, Identity, Installed, Unsigned, Whose};
use duffos_guard::panel::{Answer, Question, Verdict as Judged};
use duffos_guard::records::{self, TakenOver};
use duffos_guard::rules;
use duffos_guard::view::View;
use duffos_guard::grants;
use duffos_kcore::tally::Telling;
use duffos_lang::{shown, t, tr_name};
use duffos_pack::install::left;
use duffos_pack::sign::read_key;
use duffos_pack::{Sha256, install, is_id, keys};
use duffos_registry::{Entry, Value, programs};

use super::files::FileGiven;
use crate::gui::desktop::guard;
use crate::gui::icons::Icon;
use crate::klog::log_info;
use crate::mm::user::UserMapError;
use crate::room::{self, NoMemory};
use crate::sync::{Mutex, SpinLock};
use crate::user::telling::REFUSALS;
use crate::user::{Process, StartError};
use crate::users::{self, Sitting};
use crate::{boot, fs, registry, settings, task};

/// The SHA-256 sums of the files of the programs that come with the system and lie outside of
/// its folder, one after the other. The build makes it (`build.rs`).
static VOUCHED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/vouched-programs"));
/// So many different programs can have started each other in a row and hold the last one. Each of them
/// costs time at everything it does, and nobody needs more.
const MOST_STARTERS: usize = 8;
/// So many questions there are at most until the user starts something himself again.
const MOST_QUESTIONS: u32 = 3;
/// How long a thread waits before it looks again whether another one has its answer.
const WAIT_STEP_MS: u64 = 20;

// Why nobody was asked. It stands behind the error the program shows, and is translated there.
const IN_SAFE_MODE: &str = t!("it needs a permission, and nobody is asked for one in safe mode");
const NOBODY_THERE: &str = t!("it needs a permission, and nobody can be asked for it now");
const ASKED_ENOUGH: &str = t!("it needs a permission, and has asked too often since it was started");

/// What a start is refused with if there is no memory to find out what the program may do.
const NO_MEMORY: StartError = StartError::Memory(UserMapError::OutOfMemory);

/// Which program it is.
#[derive(PartialEq, Eq)]
enum Who {
    /// One of the system that limits itself, in this file.
    OfTheSystem(String),
    /// Any other one. `is_vouched` says that it comes with the system.
    Other { identity: Identity, is_vouched: bool },
}

/// What a program was given, for all that are the same one.
struct Given {
    who: Who,
    /// What it asks for.
    asks: Asks,
    /// Whose answers these are.
    sitting: Sitting,
    now: SpinLock<Now>,
    /// One of them has a question before the user.
    is_asking: AtomicBool,
}

/// What it comes to at the moment.
struct Now {
    rights: Rights,
    /// How many changes the registry had seen when that was read. `None` if it has to be read.
    since: Option<u64>,
    /// An answer that the registry had no room for. It holds as long as one of the programs runs.
    unkept: Option<Answered>,
}

/// Those that run. Nobody holds more than one of these locks.
static GIVEN: Mutex<Vec<Weak<Given>>> = Mutex::new("permissions", Vec::new());

/// The text at a key of the registry.
fn text_at(key: &str) -> Option<String> {
    match registry::read(key) {
        Ok(Some(Value::Text(text))) => Some(text),
        _ => None,
    }
}

/// The keys and texts that the registry has at and below a key. There are more of them the more is installed. Whoever
/// gets none for want of memory must not go on as if there were none.
fn texts_below(key: &str) -> Result<Vec<(String, String)>, NoMemory> {
    let texts = |entry: Entry| if let Value::Text(text) = entry.value { Some((entry.key, text)) } else { None };
    room::gather(registry::list(key).ok_or(NoMemory)?.into_iter().filter_map(texts))
}

/// Has the program that was installed as `file` with this `id` go on with what the user has said for himself about
/// the version before it, if that was known by its file: what he has refused to it stays refused. The Installer
/// does so for whoever has installed it. This is for everybody else, who comes to it later.
fn take_over(identity: &Identity, id: &str, file: &str) -> Result<(), NoMemory> {
    let from = matches!(identity, Identity::File(_)).then_some(file);
    let held = texts_below(&records::all_of(Whose::User))?;
    if let Some(TakenOver { values, gone }) = records::taken_over(&[file], id, &identity.place(), from, &held) {
        // Without room for it the user has said nothing about this version, and what holds is what was said when it
        // was installed.
        let _ = registry::write_texts(values, &gone, "what the version before may do");
    }
    Ok(())
}

impl Given {
    /// The one for this program. If it runs already, that is the one it has.
    fn to(who: Who, asks: Asks) -> Arc<Self> {
        let sitting = Sitting::now();
        let mut all = GIVEN.lock();
        all.retain(|given| given.strong_count() > 0);
        let is_it = |given: &Arc<Given>| given.who == who && given.asks == asks && given.sitting == sitting;
        if let Some(given) = all.iter().filter_map(Weak::upgrade).find(is_it) {
            return given;
        }
        let now = Now { rights: Rights::of_other(asks, None), since: None, unkept: None };
        let given = Arc::new(Self {
            who,
            asks,
            sitting,
            now: SpinLock::new("permission", now),
            is_asking: AtomicBool::new(false),
        });
        all.push(Arc::downgrade(&given));
        given
    }

    /// What it may do at this moment.
    fn rights(&self) -> Rights {
        let Who::Other { identity, is_vouched } = &self.who else {
            return Rights { system: false, may: self.asks, unasked: Asks::NONE };
        };
        let since = registry::generation();
        {
            let now = self.now.lock();
            if now.since == Some(since) {
                return now.rights;
            }
        }
        let kept = identity.answered(text_at);
        let mut now = self.now.lock();
        let answered = match (kept, now.unkept) {
            // What is in the registry can be newer: a no there is one, as from anybody.
            (Some(kept), Some(unkept)) => Some(kept.and(unkept)),
            (kept, unkept) => kept.or(unkept),
        };
        now.rights = match answered {
            None if *is_vouched => Rights { system: false, may: self.asks, unasked: Asks::NONE },
            answered => Rights::of_other(self.asks, answered),
        };
        now.since = Some(since);
        now.rights
    }

    /// Keeps what the user has said about it, in the registry if that has room.
    fn keep(&self, identity: &Identity, answer: Answered, process: &Process) {
        let before = identity.said_by(Whose::User, text_at);
        let all = before.map_or(answer, |before| before.then(answer));
        let id = if process.standing().folder.is_some() { process.registry_id() } else { "" };
        let values = identity.values(all, process.name(), Unsigned { file: process.file(), id });
        // Without memory for the list nothing is forgotten this time. The next answer makes up for it.
        let gone = identity.to_forget(process.file(), &texts_below(&identity::files_of_user()).unwrap_or_default());
        let kept = registry::write_texts(values, &gone, &format!("what {} may do", process.name()));
        let mut now = self.now.lock();
        if kept.is_err() {
            now.unkept = Some(now.unkept.map_or(answer, |before| before.then(answer)));
        }
        now.since = None;
    }
}

/// The turn of one thread at asking about a program.
struct Turn<'a>(&'a AtomicBool);

impl<'a> Turn<'a> {
    fn take(is_asking: &'a AtomicBool) -> Option<Self> {
        // Made only if the turn is there to be taken: one that is made is given back as well.
        (!is_asking.swap(true, Ordering::AcqRel)).then(|| Self(is_asking))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// What is known of a program that is about to start.
pub struct Starting<'a> {
    /// Its file, as it is shown, by the names it really has.
    pub path: &'a str,
    /// What is in the file.
    pub file: &'a [u8],
    /// Whether that lies in the folder of the programs of the system.
    pub is_of_the_system: bool,
    /// The id in its note, and what that says it asks for, if it does.
    pub id: &'a str,
    pub asks: Option<&'a str>,
    /// The picture its note names or describes.
    pub icon: &'a str,
}

/// What holds a program that runs.
pub struct Holders {
    /// What it was given itself. `None` for a program of the system that nothing holds.
    own: Option<Arc<Given>>,
    /// What holds those that have started it, each program once.
    starters: Vec<Arc<Given>>,
}

impl Holders {
    /// What the program may do at this moment.
    pub(super) fn rights(&self) -> Rights {
        let own = self.own.as_ref().map_or(Rights::of_system(None), |given| given.rights());
        self.starters.iter().fold(own, |rights, starter| rights.under(starter.rights()))
    }
}

/// What stands behind a program that runs.
pub struct Standing {
    /// What holds it. A file that it hands on by one of its permissions keeps this as well.
    holders: Arc<Holders>,
    /// The files that it was given since it runs.
    files: Mutex<Vec<FileGiven>>,
    /// The id in its note is its own: no other program has it.
    has_own_id: bool,
    /// The folder it was installed in, if it was.
    folder: Option<String>,
    /// Its picture, for a question about it.
    icon: Icon,
    /// How many questions there were since the user has started something.
    asked: Arc<AtomicU32>,
    /// What the program was refused.
    refused: Mutex<Vec<Refused>>,
}

/// Something that a program was refused, and why: the words that it is told.
struct Refused {
    why: &'static str,
    /// How often.
    count: u32,
    /// The log says so already.
    is_told: bool,
    /// Nobody with whom the program is counted together ([`crate::user::telling`]) was refused anything for this
    /// reason before: the log has it in any case.
    is_first: bool,
}

/// Writes to the log what the program was refused, and `more` about it.
fn tell_refused(process: &Process, why: &'static str, in_any_case: bool, more: fmt::Arguments<'_>) {
    let what = Word::refused_with(why).map_or(why, Word::shown);
    process.tells_refusal(in_any_case, || log_info!("Refused {} (program {}): {what}{more}", process.name(), process.id()));
}

impl Standing {
    /// That of a program that is about to start. `starter` is that of the program that starts it, if
    /// it is not the system.
    pub fn of(program: &Starting<'_>, starter: Option<&Standing>) -> Result<Arc<Self>, StartError> {
        // What those hold that were started by the user, or by a program that does what he wants.
        let starter = starter.filter(|starter| !starter.is_free() && !rules::is_helper(program.path));
        let (own, installed) = if program.is_of_the_system {
            let rights = Rights::of_system(program.asks);
            let limit = || Given::to(Who::OfTheSystem(String::from(program.path)), rights.may);
            ((!rights.system).then(limit), None)
        } else {
            let (identity, is_vouched, installed) = who_is(program).map_err(|NoMemory| NO_MEMORY)?;
            if let Some(here) = identity::installed_as(&installed, program.path, program.id) {
                take_over(&identity, &here.id, program.path).map_err(|NoMemory| NO_MEMORY)?;
            }
            let own = Given::to(Who::Other { identity, is_vouched }, Asks::of_note(program.asks));
            (Some(own), Some(installed))
        };
        let mut starters: Vec<Arc<Given>> = Vec::new();
        for given in starter.into_iter().flat_map(|starter| starter.holders.starters.iter().chain(&starter.holders.own)) {
            // What holds it anyway need not hold it twice.
            if !starters.iter().chain(&own).any(|other| Arc::ptr_eq(other, given)) {
                starters.push(given.clone());
            }
        }
        if starters.len() > MOST_STARTERS {
            return Err(StartError::TooManyStarters);
        }
        let here = installed.as_ref().and_then(|installed| identity::installed_as(installed, program.path, program.id));
        let has_own_id = match &installed {
            Some(installed) => here.is_some() || is_free(program.id, installed) && !has_left_files(program.id),
            // One of the system that limits itself keeps its settings like any other program. Whoever has started
            // it does not get at them that way.
            None => {
                let known = programs::of_the_system(program.id);
                starters.is_empty() && known.is_some_and(|known| known.file.eq_ignore_ascii_case(program.path))
            }
        };
        Ok(Arc::new(Self {
            has_own_id,
            folder: here.map(|here| here.folder.clone()),
            holders: Arc::new(Holders { own, starters }),
            files: Mutex::new("permissions-files", Vec::new()),
            icon: Icon::from_description(program.icon).unwrap_or(Icon::Program),
            asked: starter.map_or_else(Arc::default, |starter| starter.asked.clone()),
            refused: Mutex::new("permissions-told", Vec::new()),
        }))
    }

    /// Whether nothing holds the program: it is one of the system that does what the user wants.
    pub fn is_free(&self) -> bool {
        self.holders.own.is_none() && self.holders.starters.is_empty()
    }

    /// Whether the id in its note names something that is the program's own.
    pub fn has_own_id(&self) -> bool {
        self.has_own_id
    }

    /// What the program may do at this moment.
    pub fn rights(&self) -> Rights {
        self.holders.rights()
    }

    /// What holds it, for a file that it hands on by one of its permissions.
    pub(super) fn holders(&self) -> &Arc<Holders> {
        &self.holders
    }

    /// The files the program has without a permission: those that are its own, and those it was given.
    pub fn grants(&self, process: &Process, view: &View) -> Result<Vec<grants::Grant>, NoMemory> {
        if self.is_free() {
            return Ok(Vec::new());
        }
        let mut grants = self.own_files(process, view);
        for grant in self.files_given()?.iter().filter_map(|file| file.grant(view)) {
            room::push(&mut grants, grant)?;
        }
        Ok(grants)
    }

    /// The files that it was given since it runs.
    pub(super) fn files_given(&self) -> Result<Vec<FileGiven>, NoMemory> {
        room::gather(self.files.lock().iter().cloned())
    }

    /// Gives it more files. Returns those that are new to it.
    pub(super) fn give(&self, files: Vec<FileGiven>) -> Result<Vec<FileGiven>, NoMemory> {
        super::files::enter(&mut self.files.lock(), files)
    }

    /// The program has made a folder at `path`, a shown path. If that is a name that it was given when nothing was
    /// there, it has what comes into the folder too: it could put nothing into it otherwise.
    pub fn has_made_folder(&self, path: &str) {
        self.files.lock().iter_mut().for_each(|file| file.is_folder_now(path));
    }

    /// The files that are the program's own.
    pub(super) fn own_files(&self, process: &Process, view: &View) -> Vec<grants::Grant> {
        if self.holders.own.is_none() {
            // One of the system: its files are where everybody may read.
            return Vec::new();
        }
        let id = self.has_own_id.then_some(process.registry_id());
        let language = settings::get().language;
        grants::of_program(view, id, &view.to_disk(process.file()), self.folder.as_deref(), language.tag())
    }

    /// Has the user asked whether the program may do what it has not been allowed yet, `asks`.
    /// When this returns, whoever was refused asks the rules again. The error says why nobody was
    /// asked, or has answered.
    ///
    /// Not for the desktop's own task, which shows the question.
    pub fn ask(&self, process: &Process, asks: Asks) -> Result<(), &'static str> {
        let Some(given) = &self.holders.own else {
            return Err(NOBODY_THERE);
        };
        let Who::Other { identity, .. } = &given.who else {
            return Err(NOBODY_THERE);
        };
        let Some(_turn) = Turn::take(&given.is_asking) else {
            // The answer that somebody else gets is one for this thread as well.
            while given.is_asking.load(Ordering::Acquire) {
                if process.is_killed() {
                    return Err("");
                }
                task::sleep_ms(WAIT_STEP_MS);
            }
            return Ok(());
        };
        // It may have come in the moment before the turn was this one's.
        if given.rights().unasked.both(asks) == Asks::NONE {
            return Ok(());
        }
        if boot::safe_mode() {
            return Err(IN_SAFE_MODE);
        }
        let one_more = |asked| (asked < MOST_QUESTIONS).then_some(asked + 1);
        if self.asked.fetch_update(Ordering::Relaxed, Ordering::Relaxed, one_more).is_err() {
            return Err(ASKED_ENOUGH);
        }
        let question = Question::Permission {
            program: String::from(tr_name(process.name())),
            icon: self.icon,
            file: String::from(process.file()),
            maker: maker_of(identity),
            asks,
        };
        let mut said = None;
        guard::ask(question, &|| process.is_killed(), |answer| {
            said = Some(*answer == Answer::Yes);
            Judged::Taken
        });
        // Without an answer the question was taken back, or never stood there.
        let Some(is_yes) = said else {
            // A program that was ended meanwhile is told nothing any more. Its question counts: whoever
            // starts programs and ends them could go on with that for ever.
            if process.is_killed() {
                return Err("");
            }
            // One that the system has taken back, or not taken in, does not: when somebody is there again, the
            // program may ask.
            self.asked.fetch_sub(1, Ordering::Relaxed);
            return Err(NOBODY_THERE);
        };
        let answer = Answered { about: asks, may: if is_yes { asks } else { Asks::NONE } };
        given.keep(identity, answer, process);
        let words = asks.words().map(Word::shown).collect::<Vec<_>>().join(", ");
        if is_yes {
            log_info!("Allowed {} (program {}): {words}", process.name(), process.id());
        } else {
            log_info!("Refused {} (program {}): {words} (the user has said no)", process.name(), process.id());
            let words = WORDS.into_iter().filter(|word| asks.has(*word));
            self.refused.lock().extend(words.map(|word| Refused { why: word.refusal(), count: 0, is_told: true, is_first: false }));
        }
        Ok(())
    }

    /// Counts that the program was refused something, and writes it to the log the first time, and then how often it
    /// was. `why` is what the program is told, and `path` the file it is about, as it is shown.
    pub fn tell(&self, process: &Process, why: &'static str, path: Option<&str>) {
        if why.is_empty() || self.is_free() {
            return;
        }
        let is_first = process.is_first_refused(why);
        let telling = {
            let mut refused = self.refused.lock();
            let known = refused.iter().position(|refused| refused.why == why);
            let index = known.unwrap_or_else(|| {
                refused.push(Refused { why, count: 0, is_told: false, is_first });
                refused.len() - 1
            });
            let refused = &mut refused[index];
            refused.is_first |= is_first;
            refused.count = refused.count.saturating_add(1);
            // Another thread may have been here in between, and have a line that was only counted.
            let telling = if is_first { Telling::Whole } else { REFUSALS.at(refused.count) };
            if telling == Telling::Whole && refused.is_told { Telling::Nothing } else { telling }
        };
        match (telling, path) {
            (Telling::Whole, Some(path)) => tell_refused(process, why, is_first, format_args!(" ({})", users::in_log(path))),
            (Telling::Whole, None) => tell_refused(process, why, is_first, format_args!("")),
            (Telling::Count(count), _) => tell_refused(process, why, false, format_args!(" — {count} times by now")),
            (Telling::Nothing, _) => {}
        }
    }

    /// The program is over: writes to the log how often it was refused something, if that was more than once.
    pub fn tell_all_refusals(&self, process: &Process) {
        let refused = core::mem::take(&mut *self.refused.lock());
        for Refused { why, count, is_first, .. } in refused.into_iter().filter(|refused| REFUSALS.is_more(refused.count)) {
            tell_refused(process, why, is_first, format_args!(" — {count} times in all"));
        }
    }
}

/// Who a program is that is not of the system, whether it comes with it, and which programs were
/// installed. If there is no memory to know that, the program does not start: whoever took it for one of
/// nobody would let it have what belongs to the one that is called so.
fn who_is(program: &Starting<'_>) -> Result<(Identity, bool, Vec<Installed>), NoMemory> {
    let installed = install::described_in(texts_below(install::INSTALLED)?)?;
    let installed = room::gather(installed.into_iter().map(|program| Installed {
        // One that nobody can read stands for no maker, like none at all.
        key: program.key.as_deref().and_then(read_key),
        id: program.id,
        folder: program.folder,
    }))?;
    let sum = Sha256::of(program.file);
    let is_vouched = VOUCHED.as_chunks::<32>().0.contains(&sum);
    let signed = identity::installed_as(&installed, program.path, program.id)
        .and_then(|here| Some(Identity::Signed { id: here.id.clone(), key: here.key? }));
    Ok((signed.unwrap_or(Identity::File(sum)), is_vouched, installed))
}

/// Whether an installed program with this id was taken off and has left files with whoever is signed in. They are not for
/// one that only says that it has the same id.
fn has_left_files(id: &str) -> bool {
    let is_there = |folder: String| !matches!(fs::metadata(&folder), Err(FsError::NotFound | FsError::NotAFolder));
    text_at(&left::note_of(id)).is_some() && grants::data_folder(&users::view(), id).is_some_and(is_there)
}

/// Whether no program of the system and none that was `installed` has this id: then a program that
/// says that it is called so may have it.
fn is_free(id: &str, installed: &[Installed]) -> bool {
    // Some of the system are in no list, but every one is called like its file. What the volume
    // cannot say is no yes.
    let has_no_file = || {
        let file = format!("/System/Apps/{id}.app");
        matches!(fs::metadata(&file), Err(FsError::NotFound | FsError::NotAFolder))
    };
    is_id(id)
        && programs::of_the_system(id).is_none()
        && !installed.iter().any(|program| program.id == id)
        && has_no_file()
}

/// Who has made the program, for the question about it. `None` if nothing says so.
fn maker_of(identity: &Identity) -> Option<String> {
    let Identity::Signed { key, .. } = identity else {
        return None;
    };
    let read = |file: &str| {
        let path = format!("{}/{file}", keys::FOLDER);
        let mut bytes = [0; keys::MAX_FILE_BYTES];
        let count = fs::read_at(&path, 0, &mut bytes).ok()?;
        Some(core::str::from_utf8(&bytes[..count]).ok()?.to_string())
    };
    let maker = keys::holder_of(key, cfg!(feature = "test-mirror"), read);
    Some(format!("{}", shown(&maker)))
}
