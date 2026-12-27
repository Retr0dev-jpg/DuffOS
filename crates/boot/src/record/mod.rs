//! The boot record: which version of DuffOS is started, and every decision
//! that hangs on how the last starts went.
//!
//! It is a file of exactly 512 bytes on the EFI partition, one sector, which a
//! disk writes as a whole or not at all: after a power cut there is the old
//! record or the new one. It is text, so that it can be read from any system:
//!
//! ```text
//! DuffOS boot record 1
//! current = 0.7.0          the version that is used
//! previous = 0.6.0         the one before it, to which one can go back
//! trying =                 an update that has not been started yet
//! tried =                  a version whose first start is under way, or failed
//! failed =                 the last one that failed, until another is tried
//! unfinished = 0           starts in a row that did not get to the desktop
//! once =                   for one start: safe, recovery, choices, previous, check
//! wait = 0                 seconds the choices are shown at every start
//! entry = done             or wanted: the entry in the firmware is still to be made
//! root = 6F1C0A52-...      the partition with the system
//! oldest = 0.7.0           the oldest version that can read what is on it
//! check = 4F2A91C3         the CRC-32 of everything above; then blanks
//! ```
//!
//! The boot manager asks [`Record::next`] what to do, writes the record if it
//! has changed, and does it. If the choices have to be shown, it shows
//! [`Record::offers`], and [`Record::choose`] says what comes of the answer.
//! Showing them because of a key changes nothing: whoever does not answer then
//! gets the start there would have been without the question.
//!
//! # How a new version is tried
//!
//! The update writes `trying`. The boot manager moves it to `tried` *before* it
//! starts the version, so that whatever happens then, even in its first
//! instruction, the next start finds it there and takes the old version again.
//! The new version has proved itself when it calls [`Record::started_well`].
//! One failure is enough: a fault in a new version is nearly always there every
//! time, and it can be tried again from the page of the updates.
//!
//! All of this hangs on the record being written. If the boot manager cannot
//! write it, it starts the version that is used, but never a new one: every
//! start after it would try that one again, and if it does not work, the
//! computer would not come out of that any more. It then goes back to the
//! record it has read, takes the new version out of the kernels and asks again,
//! as if the firmware had refused to start it. What was asked for one start is
//! not done either, for the same reason: it would be done at every one.
//!
//! # What is wrong in a record
//!
//! A record whose checksum is wrong is not used at all. One field that makes no
//! sense takes nothing else with it, and counts as if nothing stood there: it
//! can only come from a version that knows more than this one, or from
//! somebody who has changed the file and worked out the checksum. Lines this
//! version does not know are written back as they were, because during an
//! update, and after going back, two versions use the same record.

mod text;

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use duffos_fs::gpt::Guid;
use duffos_pack::{compare_versions, is_version};

pub use text::{RECORD_BYTES, RecordError};

use crate::options::Options;

/// The most seconds the choices are shown at every start.
pub const LONGEST_WAIT: u8 = 60;
/// Seconds the choices are shown at every start on a computer with another
/// system beside DuffOS.
pub const WAIT_BESIDE_OTHERS: u8 = 5;
/// After this many starts in a row that did not get to the desktop, the next
/// one asks.
const UNFINISHED_TO_ASK: u8 = 2;
/// Seconds before DuffOS starts by itself where somebody asked for the
/// choices, or where they are shown because something is wrong.
const LONG_WAIT: u8 = 30;
/// The same where nothing but the record or a kernel is missing.
const MEDIUM_WAIT: u8 = 10;

/// The boot record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Record {
    current: Option<String>,
    previous: Option<String>,
    trying: Option<String>,
    tried: Option<String>,
    failed: Option<String>,
    unfinished: u8,
    once: Option<Once>,
    wait: u8,
    entry_wanted: bool,
    root: Option<Guid>,
    oldest: Option<String>,
    /// Lines of a later version, each with its end.
    unknown: String,
}

/// What can be asked for the next start only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Once {
    Safe,
    Recovery,
    /// The choices are shown.
    Choices,
    /// The version before is started.
    Previous,
    /// The volume is checked even if it says that nothing is wrong with it.
    Check,
}

/// What the boot manager does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    Start(Start),
    /// Shows the choices.
    Ask {
        why: AskWhy,
        /// The choice that is marked at first.
        marked: Choice,
        /// How long somebody has for an answer, and the choice that is made if
        /// there is none.
        seconds: u8,
        otherwise: Choice,
    },
}

/// A kernel and what it is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    pub version: String,
    pub options: Options,
}

/// Why the choices are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskWhy {
    /// Somebody pressed a key.
    Key,
    /// It was asked for before the computer was restarted.
    AskedBefore,
    /// They are shown at every start.
    Always,
    /// This many starts in a row did not get to the desktop.
    Unfinished(u8),
    /// The record is missing or damaged, or does not say which version is
    /// used.
    NoRecord,
    /// The version that is used cannot be started: its kernel is not there, or
    /// it cannot read the volume of the system any more.
    CannotStart(String),
}

/// For the log.
impl fmt::Display for AskWhy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AskWhy::Key => f.write_str("a key was pressed"),
            AskWhy::AskedBefore => f.write_str("it was asked for before the restart"),
            AskWhy::Always => f.write_str("they are shown at every start"),
            AskWhy::Unfinished(starts) => write!(f, "the last {starts} starts did not get to the desktop"),
            AskWhy::NoRecord => f.write_str("the boot record does not say which version is used"),
            AskWhy::CannotStart(version) => write!(f, "DuffOS {version} cannot be started"),
        }
    }
}

/// What can be chosen. Other systems, the setup of the computer and turning it
/// off have nothing to do with the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// What happens without a question.
    Normal,
    Safe,
    Recovery,
    /// Another version than the one that is used.
    Version(String),
}

/// Whether two texts name the same version. The name of a kernel comes from a
/// volume that does not tell small letters from large ones.
fn is_same(first: &str, second: &str) -> bool {
    first.eq_ignore_ascii_case(second)
}

fn is(field: &Option<String>, version: &str) -> bool {
    field.as_deref().is_some_and(|field| is_same(field, version))
}

fn version_of(text: &str) -> Option<String> {
    is_version(text).then(|| String::from(text))
}

impl Record {
    /// The record of a system that has just been installed. `None` if
    /// `version` is not one.
    pub fn new(version: &str, root: Guid) -> Option<Self> {
        Some(Self {
            current: Some(version_of(version)?),
            entry_wanted: true,
            root: Some(root),
            ..Self::default()
        })
    }

    /// What is used where the record is missing or cannot be read. It says
    /// nothing, so the choices are shown, and the version that is chosen is
    /// the one that is used from then on. Whether there is another system on
    /// the computer went with the record; the choices are shown for a short
    /// while at every start, or that system could be out of reach.
    ///
    /// It is written only where there is no record or a damaged one. One that
    /// the disk did not give out this time, or that a later version has written
    /// ([`RecordError::Format`]), may be as good as ever.
    pub fn lost() -> Self {
        Self {
            wait: WAIT_BESIDE_OTHERS,
            ..Self::default()
        }
    }

    /// A record made by the system that runs, where there was none that could be used:
    /// this version is used, and the latest of the others whose kernel is there, among
    /// `kernels`, is the one before. It is what somebody would choose from the list that
    /// is shown without a record ([`Self::lost`]). `None` if `version` is not one.
    pub fn made_anew(version: &str, root: Guid, kernels: &[String]) -> Option<Self> {
        let mut record = Self { wait: WAIT_BESIDE_OTHERS, ..Self::new(version, root)? };
        record.previous = record.startable(kernels).into_iter().find(|other| !is_same(other, version)).map(String::from);
        Some(record)
    }

    // --- What it says ------------------------------------------------------

    /// The version that is used.
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// The version that was used before the one that is, whether it can be started
    /// or not.
    pub fn previous(&self) -> Option<&str> {
        self.previous.as_deref()
    }

    /// An update that is tried at the next start.
    pub fn trying(&self) -> Option<&str> {
        self.trying.as_deref()
    }

    /// The last update whose first start did not get to the desktop. It is said
    /// until another one is tried.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// The version the running system can go back to, if there is one: its
    /// kernel is among `kernels`, and it can read the volume of the system.
    pub fn version_before(&self, kernels: &[String]) -> Option<&str> {
        match self.first_start() {
            // It has not taken the place of the one before it yet.
            Some(_) => self.current.as_deref().filter(|current| self.can_start(current, kernels)),
            None => self.startable_previous(kernels),
        }
    }

    /// The version that the next start comes to if this one goes well and
    /// nobody wants anything else: an update that waits, the one whose first
    /// start is under way, or the one that is used.
    pub fn next_version<'a>(&'a self, kernels: &'a [String]) -> Option<&'a str> {
        self.trial(kernels).or_else(|| self.first_start()).or_else(|| self.usual(kernels))
    }

    /// The new version whose first start is under way, as the system that runs
    /// sees it: any other start takes the name out of the record. At the next
    /// start it is one that has failed.
    pub fn first_start(&self) -> Option<&str> {
        self.tried.as_deref().filter(|tried| self.current.is_some() && !is(&self.current, tried))
    }

    /// The version that was used before the one that is, if it can be started.
    fn startable_previous(&self, kernels: &[String]) -> Option<&str> {
        self.previous.as_deref().filter(|previous| !is(&self.current, previous) && self.can_start(previous, kernels))
    }

    /// Seconds the choices are shown at every start; 0 if only when asked.
    pub fn wait(&self) -> u8 {
        self.wait
    }

    /// What was asked for the next start only. The boot manager takes it out before that
    /// start, unless it cannot write.
    pub fn once(&self) -> Option<Once> {
        self.once
    }

    /// Whether the entry in the firmware is still to be made.
    pub fn is_entry_wanted(&self) -> bool {
        self.entry_wanted
    }

    /// The partition with the system.
    pub fn root(&self) -> Option<Guid> {
        self.root
    }

    /// Whether the kernel of a version may be needed again.
    pub fn needs(&self, version: &str) -> bool {
        [&self.current, &self.previous, &self.trying, &self.tried].into_iter().any(|field| is(field, version))
    }

    /// Whether what lies on the volume of the system of a version may be of use yet, while
    /// `running` is the one that is used. That is what may be needed again, and a later
    /// version as well that was brought and is not entered yet, as long as it has not
    /// failed: whoever has brought it may be waiting for the word of the user.
    pub fn may_use(&self, version: &str, running: &str) -> bool {
        self.needs(version) || compare_versions(version, running) == Ordering::Greater && !is(&self.failed, version)
    }

    /// Whether a version can read the volume of the system.
    fn can_read_root(&self, version: &str) -> bool {
        self.oldest.as_deref().is_none_or(|oldest| compare_versions(version, oldest) != Ordering::Less)
    }

    fn can_start(&self, version: &str, kernels: &[String]) -> bool {
        self.can_read_root(version) && kernels.iter().any(|kernel| is_same(kernel, version))
    }

    /// The versions that can be started, the latest first.
    fn startable<'a>(&self, kernels: &'a [String]) -> Vec<&'a str> {
        let mut versions: Vec<&str> =
            kernels.iter().map(String::as_str).filter(|version| self.can_read_root(version)).collect();
        versions.sort_by(|a, b| compare_versions(b, a));
        versions
    }

    /// The update that is tried at the next normal start, if it can be
    /// started and is another version than the one that is used. Where no
    /// version is used, there is none to go back to, and nothing is tried.
    pub fn trial(&self, kernels: &[String]) -> Option<&str> {
        self.current.as_ref()?;
        self.trying.as_deref().filter(|trying| !is(&self.current, trying) && self.can_start(trying, kernels))
    }

    /// The version that is started when nobody wants anything else: the one
    /// that is used. If that one cannot be started, the one before it, which
    /// has worked as well, and only then the latest: that may be an update that
    /// has failed and whose kernel is still there. One of which that is known,
    /// or that is still to be tried, comes last.
    pub fn usual<'a>(&'a self, kernels: &'a [String]) -> Option<&'a str> {
        self.current.as_deref().filter(|current| self.can_start(current, kernels)).or_else(|| {
            let others: Vec<&str> = self.startable_previous(kernels).into_iter().chain(self.startable(kernels)).collect();
            let is_update = |version: &str| is(&self.trying, version) || is(&self.tried, version);
            others.iter().find(|other| !is_update(other)).or(others.first()).copied()
        })
    }

    /// The version of a normal start: an update that waits, or the usual one.
    fn normal<'a>(&'a self, kernels: &'a [String]) -> Option<&'a str> {
        self.trial(kernels).or_else(|| self.usual(kernels))
    }

    /// What [`Self::ask_once`] was called for, as a choice. `None` if nothing
    /// was asked for, if it was the choices themselves, or if it cannot be
    /// done.
    fn asked_for(&self, kernels: &[String]) -> Option<Choice> {
        let current_starts = self.current.as_deref().is_some_and(|current| self.can_start(current, kernels));
        match self.once? {
            Once::Safe if current_starts => Some(Choice::Safe),
            // The version that is used may be the very thing that is broken. Any other one
            // can put it in order.
            Once::Recovery if self.current.is_some() && self.usual(kernels).is_some() => Some(Choice::Recovery),
            // The check goes with any start, see `choose`.
            Once::Check if current_starts => Some(Choice::Normal),
            Once::Previous => self.version_before(kernels).map(|before| match self.normal(kernels) {
                // As when it was asked for in the first start of a version.
                Some(normal) if is_same(normal, before) => Choice::Normal,
                _ => Choice::Version(before.into()),
            }),
            _ => None,
        }
    }

    // --- The start ---------------------------------------------------------

    /// What this start does. `key`: somebody has pressed F8 or the space bar.
    /// `kernels`: the versions whose kernel is on the EFI partition; a kernel
    /// the firmware has just refused to start is left out, and the question
    /// asked again.
    ///
    /// The record may be another one afterwards. It is written before anything
    /// else is done; see above for what happens if it cannot be.
    pub fn next(&mut self, key: bool, kernels: &[String]) -> Next {
        let ask = |why, marked, seconds| Next::Ask { why, marked, seconds, otherwise: Choice::Normal };
        let asked_for = self.asked_for(kernels);
        if key {
            let is_offered = |choice: &Choice| self.offers(kernels).iter().any(|(offered, _)| offered == choice);
            let marked = asked_for.filter(is_offered).unwrap_or(Choice::Normal);
            return Next::Ask { why: AskWhy::Key, marked: marked.clone(), seconds: LONG_WAIT, otherwise: marked };
        }
        // What was asked for this start goes before everything else. If it
        // cannot be done, somebody who wanted something special is there to
        // choose something else. Only the check can wait for the answer to
        // another question.
        if self.once.is_some() && (asked_for.is_some() || self.once != Some(Once::Check)) {
            if let Some(start) = asked_for.and_then(|choice| self.choose(&choice, kernels)) {
                return Next::Start(start);
            }
            self.once = None;
            return ask(AskWhy::AskedBefore, Choice::Normal, LONG_WAIT);
        }

        let Some(current) = self.current.clone() else {
            return ask(AskWhy::NoRecord, Choice::Normal, MEDIUM_WAIT);
        };
        // An update is tried whatever the starts before it were like: it may
        // be what puts them right.
        if self.trial(kernels).is_none() {
            if !self.can_start(&current, kernels) {
                return ask(AskWhy::CannotStart(current), Choice::Normal, MEDIUM_WAIT);
            }
            if self.unfinished >= UNFINISHED_TO_ASK {
                return ask(AskWhy::Unfinished(self.unfinished), Choice::Safe, LONG_WAIT);
            }
        }
        if self.wait > 0 {
            return ask(AskWhy::Always, Choice::Normal, self.wait);
        }
        self.choose(&Choice::Normal, kernels).map_or(ask(AskWhy::CannotStart(current), Choice::Normal, MEDIUM_WAIT), Next::Start)
    }

    /// What can be chosen, each with the version it starts, in the order in
    /// which it is shown. Empty if there is no kernel that can be started.
    pub fn offers(&self, kernels: &[String]) -> Vec<(Choice, String)> {
        let (Some(normal), Some(usual)) = (self.normal(kernels), self.usual(kernels)) else {
            return Vec::new();
        };
        let mut offers = Vec::from([
            (Choice::Normal, String::from(normal)),
            (Choice::Safe, usual.into()),
            (Choice::Recovery, usual.into()),
        ]);
        // As long as the record knows which version is used, there is one
        // other. If it does not, or if that one cannot be started, any of the
        // others may be the one that helps.
        let others = match self.startable_previous(kernels) {
            Some(previous) if is(&self.current, usual) => Vec::from([previous]),
            None if is(&self.current, usual) => Vec::new(),
            _ => self.startable(kernels),
        };
        offers.extend(
            others.into_iter().filter(|other| !is_same(other, normal)).map(|other| (Choice::Version(other.into()), other.into())),
        );
        offers
    }

    /// Does what was chosen: says which kernel is started and what it is told.
    /// `None` if there is none for it.
    ///
    /// The record is another one afterwards, and has to be written before the
    /// kernel is started.
    pub fn choose(&mut self, choice: &Choice, kernels: &[String]) -> Option<Start> {
        let usual = String::from(self.usual(kernels)?);
        let version = match choice {
            Choice::Normal => self.trial(kernels).map_or_else(|| usual.clone(), String::from),
            Choice::Safe | Choice::Recovery => usual.clone(),
            Choice::Version(version) if self.can_start(version, kernels) => version.clone(),
            Choice::Version(_) => return None,
        };

        // From here on it is certain that something is started. Whatever that
        // is, it can check the volume, if somebody has asked for that.
        let mut options = Options {
            manager: true,
            safe: matches!(choice, Choice::Safe | Choice::Recovery),
            recovery: *choice == Choice::Recovery,
            check: self.once.take() == Some(Once::Check),
            root: self.root,
            refused: self.tried.take(),
            ..Options::default()
        };
        if self.current.is_none() {
            // The record was lost: this is a new one. There is nothing an
            // update that it may name could go back to.
            self.current = Some(version.clone());
            self.previous = self.startable(kernels).into_iter().find(|other| !is_same(other, &version)).map(String::from);
            self.trying = None;
        }
        if *choice == Choice::Normal {
            match self.trying.take() {
                Some(trying) if is_same(&trying, &version) && !is(&self.current, &version) => {
                    // The version there will be if this one fails. If there is
                    // none but this one, it can only be the one that is missing.
                    options.trial = if is_same(&usual, &version) { self.current.clone() } else { Some(usual) };
                    self.tried = Some(trying);
                }
                // An update that cannot be started has failed, too.
                Some(trying) if !is(&self.current, &trying) => options.refused = options.refused.or(Some(trying)),
                _ => {}
            }
        }
        // Where there is no other kernel than the one that has failed, it runs
        // again, and has not been left for another one.
        options.refused = options.refused.filter(|refused| !is_same(refused, &version));
        // The user is told at this start, and can look it up at any later one.
        if options.refused.is_some() {
            self.failed.clone_from(&options.refused);
        }
        // Only what is started as every day is counted: safe mode and the
        // version before do not show whether the usual start works, and a new
        // version has only one start.
        if !options.safe && options.trial.is_none() && is(&self.current, &version) {
            self.unfinished = self.unfinished.saturating_add(1);
        }
        Some(Start { version, options })
    }

    /// The kernel of `version` says that its start was a good one (see
    /// [`crate::proof`]). `safe`: it was started in safe mode, which shows
    /// nothing about the usual start. `trial`: what [`Options::trial`] has told
    /// it, the version the computer would have gone back to. That is the one to
    /// go back to from now on, and nearly always the one that was used; if that
    /// one could not be started, it is another that could. `true` if the record
    /// has changed and has to be written.
    pub fn started_well(&mut self, version: &str, safe: bool, trial: Option<&str>) -> bool {
        let before = self.clone();
        if !safe && is(&self.tried, version) {
            self.tried = None;
            self.unfinished = 0;
            if !is(&self.current, version) {
                let used = self.current.replace(version.into());
                self.previous = trial.filter(|other| !is_same(other, version)).and_then(version_of).or(used);
            }
        } else if !safe && is(&self.current, version) {
            self.unfinished = 0;
        }
        if !safe && is(&self.failed, version) {
            self.failed = None;
        }
        *self != before
    }

    /// The start of `version` was ended while the disk was locked: nobody has typed the password,
    /// so it says nothing about the version, good or bad. A new one is tried once more, and a
    /// usual start is not counted. `true` if the record has changed and has to be written.
    pub fn stopped_at_the_lock(&mut self, version: &str, safe: bool) -> bool {
        let before = self.clone();
        if safe {
            return false;
        }
        if is(&self.tried, version) {
            self.trying = self.tried.take();
        } else if is(&self.current, version) {
            self.unfinished = self.unfinished.saturating_sub(1);
        }
        *self != before
    }

    // --- What the running system asks for ----------------------------------

    /// Has an update tried at the next start. Its kernel is already on the EFI
    /// partition, whole: from the moment the record is written, the next start
    /// uses it. `false` if that cannot be: it is no version, it is the one that
    /// is used, or it cannot read the volume of the system.
    pub fn try_version(&mut self, version: &str) -> bool {
        if self.current.is_none() || is(&self.current, version) || !self.can_read_root(version) {
            return false;
        }
        let Some(version) = version_of(version) else {
            return false;
        };
        self.trying = Some(version);
        self.failed = None;
        true
    }

    /// Does not try the update that waits: another one is to take its place on the
    /// EFI partition. The record is written before its kernel is removed. `true` if
    /// it has changed.
    pub fn forget_update(&mut self) -> bool {
        self.trying.take().is_some()
    }

    /// Goes back to [`Self::version_before`] for good: the two change places.
    /// In the first start of a new version there is nothing to change: it is
    /// left again as if it had failed. An update that was waiting does not wait
    /// any more. `false` if there is no version one can go back to.
    pub fn go_back(&mut self, kernels: &[String]) -> bool {
        if self.version_before(kernels).is_none() {
            return false;
        }
        if self.first_start().is_none() {
            core::mem::swap(&mut self.current, &mut self.previous);
        }
        self.trying = None;
        self.tried = None;
        self.once = None;
        // The starts that were counted were those of the other version, or
        // from before the update.
        self.unfinished = 0;
        true
    }

    /// Gives up the version before, whose kernel has to make room for that of
    /// an update. The record is written before the kernel is removed. `true` if
    /// it has changed.
    pub fn forget_previous(&mut self) -> bool {
        self.previous.take().is_some()
    }

    /// Asks for something for the next start only; `None` takes it back.
    pub fn ask_once(&mut self, what: Option<Once>) {
        self.once = what;
    }

    /// Sets how many seconds the choices are shown at every start, at most
    /// [`LONGEST_WAIT`]; with 0 they are shown only when somebody asks.
    pub fn set_wait(&mut self, seconds: u8) {
        self.wait = seconds.min(LONGEST_WAIT);
    }

    /// The system is on another partition than the record says.
    pub fn set_root(&mut self, root: Guid) {
        self.root = Some(root);
    }

    /// The entry in the firmware is to be made by the boot manager, at the next start.
    pub fn want_entry(&mut self) {
        self.entry_wanted = true;
    }

    /// The entry in the firmware has been made.
    pub fn entry_made(&mut self) {
        self.entry_wanted = false;
    }

    /// The volume of the system is about to be changed so that no version
    /// before `version` can read it any more. The record is written *before*
    /// the volume is changed: a version that could read it and is not offered
    /// is better than one that is started and finds nothing.
    ///
    /// A new version does so only after it has proved itself. Until then the
    /// one before has to be able to take over again. `true` if the record has
    /// changed; a record that was lost does not know it any more, so it is said
    /// again at every good start.
    pub fn root_needs(&mut self, version: &str) -> bool {
        let is_later = self.oldest.as_deref().is_none_or(|oldest| compare_versions(version, oldest) == Ordering::Greater);
        if !is_later || !is_version(version) {
            return false;
        }
        self.oldest = Some(version.into());
        true
    }
}

#[cfg(test)]
mod tests;
