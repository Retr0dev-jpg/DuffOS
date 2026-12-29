//! What the firewall keeps while the system runs: how much each program has sent and received, and what
//! was kept from the programs.
//!
//! Whether a program may go somewhere is decided in [`crate::rights::reach`], by rules that are in the
//! registry. Here is what comes of it, for the calls that tell of it ([`crate::user`]) and for the network's task:
//!
//! * [`Program`] is one of the programs that have used the network. All that run and are the same one have one of
//!   these together, and it stays in the list when they have ended.
//! * [`kept_out`] writes down that something was refused: to a program, or to somebody who wanted to come to one.
//! * [`rules_changed`] says that something has changed that the rules depend on. Then the task of the network judges
//!   again what is open ([`super`]), and nobody goes by what he was told before ([`changes`]).
//!
//! Both lists have an end. No program can push the others out of them: of those that were kept from the most, the
//! oldest line goes.
//!
//! These lists name servers. So they are for programs of the system only, they are about whoever is signed in, and they go
//! when he does ([`forget_the_user`]). The log, which every program can read, names no server.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use duffos_guard::firewall::{MODE, Mode};
use duffos_kcore::rtc::DateTime;
use duffos_net::IpAddress;
pub use duffos_net::firewall::{Open, SYSTEM};
use duffos_registry::Value;

use super::clock;
use crate::klog::log_ok;
use crate::sync::Mutex;
use crate::registry;
use crate::room::{self, NoMemory};

/// So many programs are in the list. The one that was quiet for the longest time goes.
const MOST_PROGRAMS: usize = 128;
/// So much of what was refused is remembered.
const MOST_KEPT_OUT: usize = 64;

/// A program that uses the network, or has.
pub struct Program {
    /// What the judge of the frames knows it by.
    number: u32,
    /// Where its rules are, below the branch of the user as below that of the computer.
    place: String,
    name: String,
    /// It is in the folder of the system. Then it is the same one whoever uses the computer.
    is_of_the_system: bool,
    /// Nobody has to allow it anything: it is one of those, or a sample.
    comes_with_the_system: bool,
    sent: AtomicU64,
    received: AtomicU64,
    /// When it has sent or received something last, in milliseconds since the network was started.
    last_ms: AtomicU64,
    /// How often [`Self::starts`] was said and [`Self::ends`] was not.
    running: AtomicU32,
    /// Something was said about it that holds until it ends.
    has_rules_for_now: AtomicBool,
    is_listed: AtomicBool,
}

/// Those that have used the network.
static PROGRAMS: Mutex<Vec<Arc<Program>>> = Mutex::new("firewall-programs", Vec::new());

/// What was refused, the last of it at the end.
static KEPT_OUT: Mutex<Vec<KeptOut>> = Mutex::new("firewall-kept-out", Vec::new());
/// The number of the next one. Zero stands for the system.
static NEXT: AtomicU32 = AtomicU32::new(SYSTEM + 1);
/// How often something was refused since the start, and how often the user was asked.
static REFUSED: AtomicU64 = AtomicU64::new(0);
static ASKED: AtomicU64 = AtomicU64::new(0);

/// How often something has changed that the rules depend on.
static CHANGES: AtomicU64 = AtomicU64::new(0);
/// The task of the network has not looked since at what is open.
static IS_TO_LOOK: AtomicBool = AtomicBool::new(false);

impl Program {
    /// The one with its rules at `place`: that in the list, or a new one that is not in it before it uses the network.
    pub fn at(place: String, name: &str, is_of_the_system: bool, comes_with_the_system: bool) -> Arc<Self> {
        if let Some(known) = PROGRAMS.lock().iter().find(|known| known.place == place) {
            return known.clone();
        }
        Arc::new(Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            place,
            name: String::from(name),
            is_of_the_system,
            comes_with_the_system,
            sent: AtomicU64::new(0),
            received: AtomicU64::new(0),
            last_ms: AtomicU64::new(0),
            running: AtomicU32::new(0),
            has_rules_for_now: AtomicBool::new(false),
            is_listed: AtomicBool::new(false),
        })
    }

    pub fn number(&self) -> u32 {
        self.number
    }

    pub fn place(&self) -> &str {
        &self.place
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn comes_with_the_system(&self) -> bool {
        self.comes_with_the_system
    }

    pub fn sent(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }

    pub fn received(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }

    /// Whether it runs.
    pub fn runs(&self) -> bool {
        self.running.load(Ordering::Relaxed) > 0
    }

    /// One more of it starts. Returns whether none ran.
    pub fn starts(&self) -> bool {
        self.running.fetch_add(1, Ordering::Relaxed) == 0
    }

    /// One of it has ended.
    pub fn ends(&self) {
        if self.running.fetch_sub(1, Ordering::Relaxed) == 1 {
            self.has_rules_for_now.store(false, Ordering::Relaxed);
        }
    }

    /// Whether something was said about it that holds until it ends.
    pub fn is_ruled_for_now(&self) -> bool {
        self.has_rules_for_now.load(Ordering::Relaxed)
    }

    /// Something was, or that is over.
    pub fn has_rules_for_now(&self, are_there: bool) {
        self.has_rules_for_now.store(are_there, Ordering::Relaxed);
    }

    /// It has sent and received so many bytes more, or is about to.
    pub fn uses(self: &Arc<Self>, sent: usize, received: usize) {
        self.sent.fetch_add(sent as u64, Ordering::Relaxed);
        self.received.fetch_add(received as u64, Ordering::Relaxed);
        self.last_ms.store(super::millis(), Ordering::Relaxed);
        if self.is_listed.load(Ordering::Relaxed) {
            return;
        }
        let mut programs = PROGRAMS.lock();
        if programs.iter().any(|known| Arc::ptr_eq(known, self)) {
            return;
        }
        if programs.len() >= MOST_PROGRAMS {
            let quiet_since = |at: &usize| programs[*at].last_ms.load(Ordering::Relaxed);
            let Some(quietest) = (0..programs.len()).min_by_key(quiet_since) else {
                return;
            };
            programs.swap_remove(quietest).is_listed.store(false, Ordering::Relaxed);
        }
        // Without memory for it the program is not in the list this time.
        if room::push(&mut programs, self.clone()).is_ok() {
            self.is_listed.store(true, Ordering::Relaxed);
        }
    }
}

/// The programs that have used the network, those first that did so last.
pub fn programs() -> Result<Vec<Arc<Program>>, NoMemory> {
    let mut programs = room::gather(PROGRAMS.lock().iter().cloned())?;
    // Each moment is read once: one that changes while the list is put in order would be in two places.
    programs.sort_by_cached_key(|program| core::cmp::Reverse(program.last_ms.load(Ordering::Relaxed)));
    Ok(programs)
}

/// Where a program wanted to go, or somebody who wanted to come to one was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// The name it has asked for, or was given the address for.
    pub host: Option<String>,
    /// Nothing if it did not get any further than to the name.
    pub address: Option<IpAddress>,
    /// Zero if it has not said which. If somebody wanted to come in it is the one here.
    pub port: u16,
    /// [`duffos_abi::net::TCP`] and the ones after it, or zero.
    pub kind: u8,
    pub is_local: bool,
    /// Somebody else has begun it.
    pub has_come_in: bool,
}

/// Something that was refused.
#[derive(Clone)]
pub struct KeptOut {
    pub program: Arc<Program>,
    pub attempt: Attempt,
    pub times: u32,
    pub last: Option<DateTime>,
}

/// Writes down what programs were refused, or others who wanted to come to them, each with how often that was.
pub fn kept_out(attempts: Vec<(Arc<Program>, Attempt, u32)>) {
    if attempts.is_empty() {
        return;
    }
    // Before the list is taken: it asks the clock of the computer if no server has said what time it is.
    let last = clock::now().ok();
    let mut list = KEPT_OUT.lock();
    for (program, attempt, times) in attempts {
        REFUSED.fetch_add(u64::from(times), Ordering::Relaxed);
        if let Some(at) = list.iter().position(|known| known.program.place == program.place && known.attempt == attempt) {
            let mut known = list.remove(at);
            known.times = known.times.saturating_add(times);
            known.last = last;
            list.push(known);
            continue;
        }
        if list.len() >= MOST_KEPT_OUT {
            let lines = |program: &Program| list.iter().filter(|line| line.program.place == program.place).count();
            // Of several with as many lines the first one.
            let most = list.iter().map(|line| lines(&line.program)).max().unwrap_or(0);
            if let Some(at) = list.iter().position(|line| lines(&line.program) == most) {
                list.remove(at);
            }
        }
        let _ = room::push(&mut list, KeptOut { program, attempt, times, last });
    }
}

/// What was refused, the last of it first.
pub fn all_kept_out() -> Result<Vec<KeptOut>, NoMemory> {
    room::gather(KEPT_OUT.lock().iter().rev().cloned())
}

/// Forgets what was refused, for whoever has seen it.
pub fn forget_kept_out() {
    KEPT_OUT.lock().clear();
}

/// The user has signed out. Where he, or a program of his, has gone is not for the next one to see.
pub fn forget_the_user() {
    forget_kept_out();
    PROGRAMS.lock().retain(|program| {
        if !program.is_of_the_system {
            program.is_listed.store(false, Ordering::Relaxed);
        }
        program.is_of_the_system
    });
}

/// What is done where the rules say nothing. It is read each time it is needed, so that a change holds at once.
pub fn mode() -> Mode {
    match registry::read(MODE) {
        Ok(Some(Value::Text(text))) => Mode::read(&text).unwrap_or_default(),
        _ => Mode::default(),
    }
}

/// The user is asked something.
pub fn asks() {
    ASKED.fetch_add(1, Ordering::Relaxed);
}

/// How often something has changed that the rules depend on. Whoever was allowed something and finds the same number
/// again need not ask again.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::SeqCst)
}

/// Something has changed that the rules depend on: what is open is judged again, at once.
pub fn rules_changed() {
    CHANGES.fetch_add(1, Ordering::SeqCst);
    look_again();
}

/// The computer is in another network. What is a device at home is another question now, and what is open is judged again when
/// the task of the network, which says this, looks the next time.
pub(super) fn is_in_another_network() {
    CHANGES.fetch_add(1, Ordering::SeqCst);
    look_later();
}

/// Has the task of the network judge what is open.
pub fn look_again() {
    IS_TO_LOOK.store(true, Ordering::SeqCst);
    super::kick();
}

/// Has it do so when it looks at the network the next time: for one, because it could not, for want of memory.
pub(super) fn look_later() {
    IS_TO_LOOK.store(true, Ordering::SeqCst);
}

/// Whether it is to, for that task. It looks once for each time it was told.
pub(super) fn is_to_look() -> bool {
    IS_TO_LOOK.swap(false, Ordering::SeqCst)
}

/// Writes the line of the log about the start.
pub(super) fn log_start() {
    log_ok!(
        "Started firewall ({})",
        match mode() {
            Mode::Ask => "asks before a program reaches a new server; closed to others",
            Mode::Allowed => "programs reach only what was allowed; nobody is asked; closed to others",
            Mode::Blocked => "blocks everything; nothing goes over the cable",
        }
    );
}

/// The line about the end.
pub(super) fn log_stop() {
    let count = |number: &AtomicU64, one, more| duffos_net::words::count(number.load(Ordering::Relaxed), one, more);
    log_ok!(
        "Stopped firewall ({}, {} refused)",
        count(&ASKED, "question", "questions"),
        count(&REFUSED, "attempt", "attempts")
    );
}
