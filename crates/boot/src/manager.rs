//! What the boot manager does, from the boot record to the kernel.
//!
//! [`crate::record`] decides which version is started. Here is what happens
//! around that: when the record is written, what comes of it if something does
//! not work, and what else somebody can choose. The boot manager itself is only
//! what the firmware has to be asked for ([`Computer`]).
//!
//! The order is this, and each step has its reason:
//!
//! 1. The record is read, and the kernels that are there.
//! 2. If the firmware has no entry for DuffOS yet, it is made.
//! 3. The record says what is done, or somebody chooses it.
//! 4. The record is written, *before* the firmware even reads the kernel. A
//!    kernel that is damaged can bring down the firmware that looks at it; at the
//!    next start the record says that this version has failed.
//! 5. The kernel is read and started.
//!
//! A kernel the firmware refuses, or that comes back, is left out, and it goes on
//! with step 3. So there is an end to it: with every round there is one less.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::entry::{self, EntryError, LoadOption, Variables};
use crate::next::NextStart;
use crate::options::Options;
use crate::origin::HardDrive;
use crate::record::{AskWhy, Choice, Next, Once, RECORD_BYTES, Record, RecordError, Start};
use crate::volume::{self, BOOT_MANAGER};

/// What the entry in the firmware is called.
pub const ENTRY_NAME: &str = "DuffOS";
/// The most versions beside the usual one that are shown. The list has to fit a
/// console with 25 rows, where nothing can be moved up.
const MOST_VERSIONS: usize = 8;
/// The most systems that are shown, for the same reason.
const MOST_SYSTEMS: usize = 14;

/// What the boot manager needs of the computer. The errors are what the firmware
/// said.
pub trait Computer: Variables {
    /// A kernel that is in memory and can be started.
    type Kernel;

    /// The version of the boot manager. The kernel is told of it.
    fn version(&self) -> &str;
    /// The boot record, whatever is in the file. `None` if there is none.
    fn read_record(&mut self) -> Result<Option<Vec<u8>>, String>;
    /// Writes the boot record in place. It is on the medium afterwards: what is
    /// started next may stand still for ever, and then somebody pulls the plug.
    fn write_record(&mut self, bytes: &[u8; RECORD_BYTES]) -> Result<(), String>;
    /// The versions whose kernel is there.
    fn kernels(&mut self) -> Result<Vec<String>, String>;
    /// The EFI partition the boot manager was started from.
    fn partition(&self) -> Option<HardDrive>;
    /// Whether what the firmware starts from this partition without an entry
    /// (`volume::WITHOUT_ENTRY`) is this boot manager once more.
    fn starts_us_without_entry(&mut self) -> bool;
    /// Whether somebody presses F8 or the space bar.
    fn is_key_pressed(&mut self) -> bool;
    /// Shows a list and says which row was chosen. `None` if nobody was there.
    fn ask(&mut self, question: &Question<'_>) -> Option<usize>;
    /// Has the firmware read a kernel and check it, and tells it its options.
    fn load(&mut self, version: &str, options: &Options) -> Result<Self::Kernel, Refusal>;
    /// A line of the log.
    fn say(&mut self, line: fmt::Arguments<'_>);
}

/// Why the firmware does not start a kernel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Secure Boot is on, and the kernel is signed by nobody the firmware knows.
    Signature,
    /// This is what it says.
    Other(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Signature => f.write_str("its signature is not one it knows"),
            Refusal::Other(why) => f.write_str(why),
        }
    }
}

/// A list somebody can choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question<'a> {
    /// The version that a start like any other takes. `None` if none can be
    /// started.
    pub version: Option<&'a str>,
    /// What the user has to know.
    pub notice: Option<&'a Notice>,
    pub rows: &'a [Row],
    /// The row that is marked at first.
    pub marked: usize,
    /// How long somebody has for an answer. `None` if it waits for one.
    pub seconds: Option<u8>,
}

/// A row of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A start like any other.
    Start,
    Safe,
    /// The version that was used before this one.
    Before(String),
    /// Another version, where nobody knows which one is the right one.
    Version(String),
    /// Other systems the firmware can start: their names.
    Others(Vec<String>),
    /// The computer starts again and shows its settings.
    Settings,
    TurnOff,
    /// One of the other systems, in a list of their own.
    System(String),
    /// Back to the first list.
    Back,
}

/// For the log.
impl fmt::Display for Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Row::Start => f.write_str("start DuffOS"),
            Row::Safe => f.write_str("safe mode"),
            Row::Before(version) => write!(f, "the version before, {version}"),
            Row::Version(version) => write!(f, "version {version}"),
            Row::Others(names) if names.len() == 1 => write!(f, "another system, {}", names[0]),
            Row::Others(_) => f.write_str("another system"),
            Row::Settings => f.write_str("the settings of the computer"),
            Row::TurnOff => f.write_str("turn off"),
            Row::System(name) => f.write_str(name),
            Row::Back => f.write_str("back"),
        }
    }
}

/// What the user has to know while the list is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// This many starts in a row did not get to the desktop.
    Unfinished(u8),
    /// Nobody knows any more which version is used.
    NoRecord,
    /// The version that is used cannot be started: its kernel is missing, or it
    /// cannot read the volume of the system any more.
    CannotStart(String),
    /// The firmware does not start this version.
    Refused(String, Refusal),
    /// This version has ended by itself.
    CameBack(String),
    /// The record cannot be written, so this new version is not tried.
    NotTried(String),
    /// There is no version that can be started.
    NoVersion,
    /// The firmware does not take the wish to show its settings.
    NoSettings,
    /// The firmware does not take the wish to start another system.
    NoOther,
}

/// How it ends.
#[derive(Debug, PartialEq, Eq)]
pub enum End<K> {
    /// The kernel is started. If it comes back, [`Manager::came_back`] has to be
    /// told, and it goes on.
    Start { version: String, kernel: K },
    /// The computer starts again. The firmware knows already what it does then.
    Restart,
    TurnOff,
    /// Nothing can be started, and nobody is there. The firmware may have another
    /// entry it can try.
    Nothing,
}

/// What came of the list.
enum Answer {
    Start(Choice),
    Restart,
    TurnOff,
    Nothing,
}

/// The boot manager.
pub struct Manager {
    /// What the next decision is made from. It is the record as it was read, until
    /// a kernel was started.
    record: Record,
    /// What the file says. `None` if that is no record, or if nobody knows.
    in_file: Option<Record>,
    /// Whether the file may be written.
    may_write: bool,
    /// The versions that are left to be started.
    kernels: Vec<String>,
    is_key_pressed: bool,
    /// What the next list has to say.
    notice: Option<Notice>,
    /// An update that was left out because nobody could have known that it was tried.
    waiting: Option<String>,
    /// What was asked for this start only and is not done for the same reason.
    not_done: Option<Once>,
}

impl Manager {
    /// Reads what is there and makes the entry in the firmware, if that is still to
    /// be done.
    pub fn new(computer: &mut impl Computer) -> Self {
        let (record, may_write) = match computer.read_record() {
            Ok(Some(bytes)) => match Record::parse(&bytes) {
                Ok(record) => (Some(record), true),
                Err(error) => {
                    computer.say(format_args!("The boot record cannot be used: {error}"));
                    // A later version has written it, and that one can read it.
                    (None, !matches!(error, RecordError::Format(_)))
                }
            },
            Ok(None) => {
                computer.say(format_args!("There is no boot record"));
                (None, true)
            }
            Err(why) => {
                computer.say(format_args!("The boot record cannot be read ({why})"));
                (None, false)
            }
        };
        let kernels = computer.kernels().unwrap_or_else(|why| {
            computer.say(format_args!("The folder with the kernels cannot be read ({why})"));
            Vec::new()
        });
        let mut manager = Self {
            record: record.clone().unwrap_or_else(Record::lost),
            in_file: record,
            may_write,
            kernels,
            is_key_pressed: false,
            notice: None,
            waiting: None,
            not_done: None,
        };
        manager.make_entry(computer);
        manager.is_key_pressed = computer.is_key_pressed();
        manager
    }

    /// Makes the entry in the firmware, if the record says that it is wanted. It
    /// never is only because there is none: on a disk that is in another computer
    /// for a while, DuffOS would push itself to the front there.
    ///
    /// The record says that it is made before it is. There is firmware that stands
    /// still when it is told something like that, and it must not do so at every
    /// start.
    fn make_entry(&mut self, computer: &mut impl Computer) {
        if !self.record.is_entry_wanted() {
            return;
        }
        let wanted = self.record.clone();
        self.record.entry_made();
        let record = self.record.clone();
        if !self.write(computer, &record) {
            self.record = wanted;
            return;
        }
        let made = match computer.partition() {
            Some(partition) => {
                entry::install_entry(computer, &LoadOption::file(&partition, BOOT_MANAGER, ENTRY_NAME))
            }
            None => Err(EntryError::NoPartition),
        };
        match made {
            Ok(number) => computer.say(format_args!("The firmware has an entry for DuffOS now (Boot{number:04X})")),
            Err(error) => {
                computer.say(format_args!("The entry in the firmware could not be made: {error}"));
                self.record = wanted.clone();
                self.write(computer, &wanted);
            }
        }
    }

    /// Writes the record if the file says something else. `false` if that did not
    /// work.
    fn write(&mut self, computer: &mut impl Computer, record: &Record) -> bool {
        if self.in_file.as_ref() == Some(record) {
            return true;
        }
        // After a write that failed the file may say one or the other.
        self.in_file = None;
        if !self.may_write {
            computer.say(format_args!("The boot record is left as it is"));
            return false;
        }
        if let Err(why) = computer.write_record(&record.bytes()) {
            computer.say(format_args!("The boot record cannot be written ({why})"));
            return false;
        }
        self.in_file = Some(record.clone());
        true
    }

    /// Goes on until there is something to be done.
    pub fn run<C: Computer>(&mut self, computer: &mut C) -> End<C::Kernel> {
        loop {
            let mut record = self.record.clone();
            let mut is_answer = false;
            let start = match record.next(self.is_key_pressed, &self.kernels) {
                Next::Start(start) => start,
                Next::Ask { why, marked, seconds, otherwise } => {
                    let end = match self.ask(computer, &record, &why, &marked, seconds, otherwise) {
                        // It is one that is offered, so there is a kernel for it.
                        Answer::Start(choice) => match record.choose(&choice, &self.kernels) {
                            Some(start) => Ok(start),
                            None => Err(End::Nothing),
                        },
                        Answer::Restart => Err(End::Restart),
                        Answer::TurnOff => Err(End::TurnOff),
                        Answer::Nothing => Err(End::Nothing),
                    };
                    is_answer = true;
                    match end {
                        Ok(start) => start,
                        Err(end) => {
                            // What was asked for this start only is not asked again
                            // at the next one.
                            if record != self.record {
                                self.write(computer, &record);
                            }
                            return end;
                        }
                    }
                }
            };
            let Start { version, mut options } = start;
            let is_new = options.trial.is_some();
            options.by = Some(computer.version().into());
            if let Some(update) = &self.waiting {
                // It has not failed, and goes on waiting.
                record.try_version(update);
                options.refused = options.refused.filter(|refused| !refused.eq_ignore_ascii_case(update));
            }
            if self.not_done.is_some() {
                // If the disk takes the record after all, the system finds it there and says
                // that it was not done.
                record.ask_once(self.not_done);
            }
            if !self.write(computer, &record) {
                if is_new {
                    // Nobody would know at the next start that it was tried, and if it
                    // does not work, the computer would try it for ever.
                    computer.say(format_args!("DuffOS {version} is not tried: the next start could not know of it"));
                    self.leave_out(&version, Notice::NotTried(version.clone()));
                    self.waiting = Some(version);
                    continue;
                }
                // The same is true of what was asked for one start. Whoever chooses
                // something from the list gets it: they are there at the next start, too.
                if let Some(once) = self.record.once().filter(|_| !is_answer) {
                    let asked = NextStart::from_once(once);
                    computer.say(format_args!("This start is not {asked}, as it was asked for: every one after it would be the same"));
                    self.record.ask_once(None);
                    self.not_done = Some(once);
                    continue;
                }
            }
            match computer.load(&version, &options) {
                Ok(kernel) => {
                    self.record = record;
                    // What was not done is in the file for the system to find. If the kernel
                    // comes back, it is no more to be done than before.
                    self.record.ask_once(None);
                    computer.say(format_args!("Starting DuffOS {version} ({})", options.text()));
                    return End::Start { version, kernel };
                }
                Err(why) => {
                    let file = volume::kernel_path(&version);
                    let file = file.rsplit('/').next().unwrap_or(&file);
                    computer.say(format_args!("The firmware refused {file}: {why}"));
                    self.leave_out(&version, Notice::Refused(version.clone(), why));
                }
            }
        }
    }

    /// The kernel that was started has come back, which no kernel does that works.
    pub fn came_back(&mut self, computer: &mut impl Computer, version: &str, why: &str) {
        computer.say(format_args!("DuffOS {version} has ended by itself ({why})"));
        self.leave_out(version, Notice::CameBack(version.into()));
    }

    fn leave_out(&mut self, version: &str, notice: Notice) {
        self.kernels.retain(|kernel| !kernel.eq_ignore_ascii_case(version));
        self.notice = Some(notice);
    }

    /// Shows what can be chosen until something is.
    fn ask(
        &mut self,
        computer: &mut impl Computer,
        record: &Record,
        why: &AskWhy,
        marked: &Choice,
        seconds: u8,
        otherwise: Choice,
    ) -> Answer {
        let offers = self.offers(record);
        let version = offers.iter().find(|(choice, _)| *choice == Choice::Normal).map(|(_, version)| version.as_str());
        let mut rows: Vec<(Row, Option<Choice>)> = Vec::new();
        for (choice, version) in &offers {
            let row = match choice {
                Choice::Normal => Row::Start,
                Choice::Safe | Choice::Recovery => Row::Safe,
                Choice::Version(_) if record.version_before(&self.kernels) == Some(version) => Row::Before(version.clone()),
                Choice::Version(_) => Row::Version(version.clone()),
            };
            rows.push((row, Some(choice.clone())));
        }
        let own = computer.partition().and_then(|partition| partition.guid);
        let is_ours = computer.starts_us_without_entry();
        let systems = entry::other_systems(computer, own, is_ours).unwrap_or_else(|error| {
            computer.say(format_args!("The other systems are not known: {error}"));
            Vec::new()
        });
        if !systems.is_empty() {
            rows.push((Row::Others(systems.iter().map(|(_, name)| name.clone()).collect()), None));
        }
        if entry::has_settings(computer) {
            rows.push((Row::Settings, None));
        }
        rows.push((Row::TurnOff, None));

        let mut notice = self.notice.take().or_else(|| match why {
            _ if offers.is_empty() => Some(Notice::NoVersion),
            AskWhy::Unfinished(starts) => Some(Notice::Unfinished(*starts)),
            AskWhy::NoRecord => Some(Notice::NoRecord),
            AskWhy::CannotStart(version) => Some(Notice::CannotStart(version.clone())),
            AskWhy::Key | AskWhy::AskedBefore | AskWhy::Always => None,
        });
        // Whoever wants to put things right gets there by safe mode.
        let marked = if *marked == Choice::Recovery { &Choice::Safe } else { marked };
        let mut marked = rows.iter().position(|(_, choice)| choice.as_ref() == Some(marked)).unwrap_or(0);
        // Without a version nothing starts by itself.
        let mut seconds = (!offers.is_empty()).then_some(seconds);
        let (rows, choices): (Vec<Row>, Vec<Option<Choice>>) = rows.into_iter().unzip();
        computer.say(format_args!("Showing the choices: {why}"));
        loop {
            let question = Question { version, notice: notice.as_ref(), rows: &rows, marked, seconds };
            let Some(chosen) = computer.ask(&question).filter(|chosen| *chosen < rows.len()) else {
                computer.say(format_args!("Nobody has chosen anything"));
                return if offers.is_empty() { Answer::Nothing } else { Answer::Start(otherwise) };
            };
            computer.say(format_args!("Chosen: {}", rows[chosen]));
            if let Some(choice) = &choices[chosen] {
                return Answer::Start(choice.clone());
            }
            // Somebody is there.
            (marked, seconds) = (chosen, None);
            match &rows[chosen] {
                Row::Others(_) => {
                    let Some(number) = choose_system(computer, version, &systems) else {
                        notice = None;
                        continue;
                    };
                    match entry::start_next(computer, number) {
                        Ok(()) => return Answer::Restart,
                        Err(error) => {
                            computer.say(format_args!("The other system cannot be started: {error}"));
                            notice = Some(Notice::NoOther);
                        }
                    }
                }
                Row::Settings => match entry::show_settings(computer) {
                    Ok(()) => return Answer::Restart,
                    Err(error) => {
                        computer.say(format_args!("The settings of the computer cannot be shown: {error}"));
                        notice = Some(Notice::NoSettings);
                    }
                },
                _ => return Answer::TurnOff,
            }
        }
    }

    /// What the record offers, as far as it is shown. The program for putting
    /// things right is not a part of the system yet, and safe mode is there.
    fn offers(&self, record: &Record) -> Vec<(Choice, String)> {
        let mut versions = 0;
        let mut offers = record.offers(&self.kernels);
        offers.retain(|(choice, _)| {
            versions += usize::from(matches!(choice, Choice::Version(_)));
            *choice != Choice::Recovery && versions <= MOST_VERSIONS
        });
        offers
    }
}

/// Which of the other systems is meant. `None` if none is.
fn choose_system(computer: &mut impl Computer, version: Option<&str>, systems: &[(u16, String)]) -> Option<u16> {
    if let [(number, _)] = systems {
        return Some(*number);
    }
    let shown = &systems[..systems.len().min(MOST_SYSTEMS)];
    let rows: Vec<Row> = shown.iter().map(|(_, name)| Row::System(name.clone())).chain([Row::Back]).collect();
    let chosen = computer.ask(&Question { version, notice: None, rows: &rows, marked: 0, seconds: None })?;
    computer.say(format_args!("Chosen: {}", rows.get(chosen)?));
    systems.get(chosen).filter(|_| chosen < shown.len()).map(|(number, _)| *number)
}

#[cfg(test)]
mod tests;
