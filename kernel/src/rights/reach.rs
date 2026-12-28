//! Where a program may go on the network: the firewall, on the way out.
//!
//! The permission `network` says that a program may use the network at all. Where to is another question, which the user
//! is asked the first time the program wants to reach a server ([`go`]). His answers are rules in the registry, beside
//! what else was said about the program (`duffos_guard::reach`), and what they come to is worked out there, where it is
//! tested. Here is who is judged, and how he is asked.
//!
//! # Who is judged
//!
//! The program, and everybody who holds it because he has started it ([`Way`]): a program could otherwise have another
//! one go where it may not. The question names both, and the answer is kept for the one that nothing was said about.
//! A program that comes with the system may go where nobody has forbidden it to; the others are asked about. All that run
//! and are the same one have one [`Caller`] together.
//!
//! # Names
//!
//! A name is judged before a name server is asked for it: whoever asks for `secret.of.somebody.example` has told somebody
//! the secret. When a program connects to an address, it is judged by the names that it was given that address for,
//! the last ones that it has asked for ([`Names`]). An address that it was given by no name stands for itself.
//!
//! # Not two questions for one thing
//!
//! Of a program that asks for the network alone, and does not say in its note where it wants to go, the user is not asked
//! first whether it may use the network, and then where to. The second question is enough, and a yes to it is one to the
//! first as well ([`is_left_to_the_firewall`]).
//!
//! # Not to be worn out
//!
//! A program that was refused something [`MOST_NOES`] times since the user has started something is asked about nothing
//! more: what it wants is refused, and stands in the list of what was kept out. Nobody is asked about anything while the
//! computer is locked, and that nobody has answered is not remembered.
//!
//! Who may come to a program is asked and judged beside this ([`super::entrance`]), with the same rules, callers and noes.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_abi::Error;
use duffos_guard::asks::{Answered, Asks, Word};
use duffos_guard::firewall::{Decision, Mode, rules_of_the_system};
use duffos_guard::identity::{self, Identity, Unsigned, Whose, Written};
use duffos_guard::panel::{Answer, Asking, Other, Question, Verdict as Judged};
use duffos_guard::reach::{
    Asked, Choice, Entrance, Goal, Host, IpAddress, Name, Names, Open, Protocol, Rule, Rules, Said, Scope, Subnet, Wish, judge,
    judge_entrance, scope_of,
};
use duffos_guard::records;
use duffos_guard::rules::{self, Verdict};
use duffos_lang::{tf, tr, tr_name};
use duffos_net::State;

use super::standing::{Holders, Starting, Turn, WAIT_STEP_MS, maker_of, values_below};
use crate::gui::desktop::{self, FIREWALL_PAGE, Notification, guard};
use crate::gui::icons::Icon;
use crate::klog::{log_info, log_warn};
use crate::net::firewall::{self, Attempt, Program};
use crate::room::{self, NoMemory};
use crate::sync::Mutex;
use crate::user::Process;
use crate::users::{self, Sitting};
use crate::{net, registry, task};

/// So many noes there are until the user starts something himself again.
pub(super) const MOST_NOES: u32 = 3;
/// What stands in the log behind the name of a program that was refused a connection. The log is for every program to
/// read, so it does not say where to.
const REFUSED: &str = "a connection, by the firewall";

/// A program as the firewall knows it, for all that are the same one.
pub struct Caller {
    /// What it has sent and received, and where its rules are.
    program: Arc<Program>,
    /// Who it is, if it is not one of the system.
    identity: Option<Identity>,
    /// Whose rules these are.
    sitting: Sitting,
    /// What a question about it shows.
    icon: Icon,
    file: String,
    /// The id it was installed with; empty for one that was not.
    id: String,
    said: Mutex<Known>,
    /// The names it was given addresses for.
    names: Mutex<Names>,
    /// There is a question about it before the user.
    is_asking: AtomicBool,
    /// The user knows that there is no room for more rules about it.
    has_told_no_room: AtomicBool,
}

/// What was said about it.
#[derive(Default)]
struct Known {
    own: Rules,
    common: Rules,
    /// How many changes the registry had seen when these were read. `None` if nobody has read them yet.
    since: Option<u64>,
    /// What holds until the last one of them ends.
    for_now: Rules,
    /// How many lines in the registry are no rules.
    unread: usize,
}

impl Known {
    /// Whether these rules were read when the registry had seen that many changes, or later.
    fn is_of(&self, since: u64) -> bool {
        self.since.is_some_and(|read| read >= since)
    }
}

/// That a program runs. As long as nobody has one of these for a [`Caller`], what was said about it until it ends is over:
/// a connection that it has closed can need its caller for some seconds yet.
pub(super) struct Runs {
    caller: Arc<Caller>,
    /// None ran when this one started.
    pub is_first: bool,
}

impl Runs {
    fn new(caller: Arc<Caller>) -> Self {
        let is_first = caller.program.starts();
        Self { caller, is_first }
    }

    pub(super) fn caller(&self) -> &Arc<Caller> {
        &self.caller
    }
}

impl Drop for Runs {
    fn drop(&mut self) {
        self.caller.program.ends();
    }
}

/// Those that run, or have a connection yet.
static CALLERS: Mutex<Vec<Weak<Caller>>> = Mutex::new("firewall-callers", Vec::new());

/// The lines of a list of rules in the registry.
fn lines_at(key: &str) -> Option<Vec<String>> {
    registry::read(key).ok().flatten().as_ref().map(records::lines_in)
}

impl Caller {
    /// The one for this program, which starts. If it runs already, that is the one it has. `identity` is there for one
    /// that is not of the system; `is_vouched` says that it comes with the system all the same. `id` is the one it was
    /// installed with.
    pub(super) fn to(program: &Starting<'_>, identity: Option<&Identity>, is_vouched: bool, id: &str) -> Runs {
        let user = format!("{}/", Whose::User.branch());
        let place = match identity {
            Some(identity) => identity.place(),
            // A file whose name no key can have has no rules. It has its line in the lists all the same.
            None => rules_of_the_system(Whose::User, program.path)
                .and_then(|key| key.strip_prefix(&user).map(String::from))
                .unwrap_or_else(|| String::from(program.path)),
        };
        let sitting = Sitting::now();
        let mut callers = CALLERS.lock();
        callers.retain(|caller| caller.strong_count() > 0);
        let is_it = |caller: &Arc<Caller>| caller.program.place() == place && caller.sitting == sitting;
        if let Some(caller) = callers.iter().filter_map(Weak::upgrade).find(is_it) {
            let runs = Runs::new(caller);
            if runs.is_first {
                runs.caller.said.lock().for_now = Rules::default();
                runs.caller.has_told_no_room.store(false, Ordering::Relaxed);
            }
            return runs;
        }
        let is_of_the_system = identity.is_none();
        let caller = Arc::new(Self {
            program: Program::at(place, program.name, is_of_the_system, is_of_the_system || is_vouched),
            identity: identity.cloned(),
            sitting,
            icon: Icon::from_description(program.icon).unwrap_or(Icon::Program),
            file: String::from(program.path),
            id: String::from(id),
            said: Mutex::new("firewall-rules", Known::default()),
            names: Mutex::new("firewall-names", Names::default()),
            is_asking: AtomicBool::new(false),
            has_told_no_room: AtomicBool::new(false),
        });
        callers.push(Arc::downgrade(&caller));
        Runs::new(caller)
    }

    /// What it has sent and received, for whoever counts it.
    pub fn program(&self) -> &Arc<Program> {
        &self.program
    }

    /// The question that stands before the user, if this task may ask one: there is one about a program at a time.
    pub(super) fn turn(&self) -> Option<Turn<'_>> {
        Turn::take(&self.is_asking)
    }

    /// Waits until the user has answered the question of somebody else about this program.
    pub(super) fn wait_for_the_other(&self, process: &Process) -> Result<(), Error> {
        while self.is_asking.load(Ordering::Acquire) {
            if process.is_killed() {
                return Err(Error::Interrupted);
            }
            task::sleep_ms(WAIT_STEP_MS);
        }
        Ok(())
    }

    /// What one of the two has in the registry about it, and how many lines of that are no rules.
    fn rules_of(&self, whose: Whose) -> (Rules, usize) {
        let mut unread = 0;
        let mut count = |_: &str| unread += 1;
        let rules = match &self.identity {
            Some(identity) => identity.rules_of(whose, lines_at, &mut count),
            None => {
                let lines = lines_at(&format!("{}/{}", whose.branch(), self.program.place())).unwrap_or_default();
                Rules::read(lines.iter().map(String::as_str), &mut count)
            }
        };
        (rules, unread)
    }

    /// Does something with what was said about it, as that is at this moment.
    fn with_said<T>(&self, work: impl FnOnce(&Known) -> T) -> T {
        // Before the values: whatever changes from here on is another change.
        let since = registry::generation();
        {
            let said = self.said.lock();
            if said.is_of(since) {
                return work(&said);
            }
        }
        let ((own, unread), (common, more)) = (self.rules_of(Whose::User), self.rules_of(Whose::Computer));
        let unread = unread + more;
        let (result, is_new) = {
            let mut said = self.said.lock();
            // Somebody else may have read them meanwhile, and later than this one. Older ones never take the place of
            // newer ones, and what is read here is what the work goes by, or something newer: a rule that was
            // taken back while two of them read would be good for a connection yet.
            let is_newer = !said.is_of(since);
            let is_new = is_newer && unread > 0 && said.unread != unread;
            if is_newer {
                (said.own, said.common, said.unread, said.since) = (own, common, unread, Some(since));
            }
            (work(&said), is_new)
        };
        if is_new {
            // Not which ones: they may name a server.
            let lines = duffos_net::words::count(unread as u64, "line is no rule", "lines are no rules");
            log_warn!("Firewall — {lines} among those for {}; whoever wanted something with that has not got it", self.program.name());
        }
        result
    }

    /// What was said about a wish.
    fn says(&self, wish: Wish<'_>, networks: &[Subnet]) -> Said {
        let nothing = Rules::default();
        self.with_said(|said| {
            judge(&said.for_now, &nothing, wish, networks).or(judge(&said.own, &said.common, wish, networks))
        })
    }

    /// What was said about who may come to this port of it.
    fn says_of_entrance(&self, port: u16, protocol: Protocol) -> Entrance {
        let nothing = Rules::default();
        self.with_said(|said| {
            judge_entrance(&said.for_now, &nothing, port, protocol).or(judge_entrance(&said.own, &said.common, port, protocol))
        })
    }

    /// What the user has said for himself, and what an administrator has.
    pub(super) fn both_rules(&self) -> (Rules, Rules) {
        self.with_said(|said| (said.own.clone(), said.common.clone()))
    }

    /// Writes down what the user has said about it. Returns whether the registry had room for it.
    pub(super) fn write(&self, answered: Option<Answered>, rules: Option<&Rules>) -> bool {
        // One of the system is never asked about.
        let Some(identity) = &self.identity else {
            return false;
        };
        let here = Unsigned { file: &self.file, id: &self.id };
        let values = identity.values(Written { answered, rules }, self.program.name(), here);
        // Without memory for the list nothing is forgotten this time. The next answer makes up for it.
        let gone = identity.to_forget(&self.file, &values_below(&identity::files_of_user()).unwrap_or_default());
        registry::replace_together(values, &gone, &format!("what {} may do", self.program.name())).is_ok()
    }

    /// Takes in a rule that holds until the program ends.
    fn say_for_now(&self, rule: Rule) {
        self.said.lock().for_now.say_for_now(rule);
        self.program.gets_rules_for_now();
        firewall::rules_changed();
    }

    /// Keeps the answer of the user, and `answered`, what it is about the permissions, with it. What the registry has no
    /// room for holds until the program ends. Returns whether all of it was written down.
    fn keep(&self, rule: Rule, answered: Option<Answered>, is_for_now: bool) -> bool {
        if !is_for_now {
            let (mut own, _) = self.both_rules();
            let is_kept = own.say(rule.clone()).is_ok() && self.write(answered, Some(&own));
            if is_kept {
                return true;
            }
            if !self.has_told_no_room.swap(true, Ordering::Relaxed) {
                let text = tf!(
                    "The firewall cannot keep more rules about {program}. What you say about it holds until it ends.",
                    program = tr_name(self.program.name())
                );
                desktop::notify_with_page(Notification { title: tr("No room for another rule"), text: &text }, FIREWALL_PAGE);
            }
        }
        self.say_for_now(rule);
        false
    }

    /// The names it was given this address for, the newest first.
    fn names_of(&self, address: IpAddress) -> Result<Vec<Name>, NoMemory> {
        room::gather(self.names.lock().of(address).cloned())
    }

    /// The program is about to be told where this name leads. Without memory for that it is told nothing: it could go
    /// there as if nobody knew the name.
    fn has_learned(&self, name: &Name, addresses: &[IpAddress]) -> Result<(), NoMemory> {
        Ok(self.names.lock().learn(name, addresses)?)
    }
}

/// Who has to be allowed to go somewhere if a program is to go there. A connection keeps it as long as it is there.
pub struct Way {
    /// What the permissions say of it.
    holders: Arc<Holders>,
    own: Arc<Caller>,
    /// Those who hold it because they have started it, the last one at the end.
    starters: Vec<Arc<Caller>>,
}

/// What becomes of a wish.
enum Found<'a> {
    Yes,
    /// The rules about this one refuse it.
    No(&'a Arc<Caller>),
    /// Nobody has said anything about this one.
    Ask(&'a Arc<Caller>),
}

/// Where a program wants to go.
#[derive(Clone, Copy)]
pub enum To<'a> {
    /// To the computer with this name.
    Name(&'a Name),
    Address(IpAddress),
}

/// That a program may go somewhere, as that was judged.
pub struct Pass {
    /// [`firewall::changes`] at that time.
    pub change: u64,
    /// The names that it was given the address for, the newest first.
    pub names: Vec<Name>,
}

impl Way {
    pub(super) fn new(holders: Arc<Holders>, own: Arc<Caller>, starter: Option<&Way>) -> Self {
        let mut starters: Vec<Arc<Caller>> = Vec::new();
        for caller in starter.into_iter().flat_map(|starter| starter.starters.iter().chain([&starter.own])) {
            // Who has started a copy of himself is judged once.
            if !Arc::ptr_eq(caller, &own) && !starters.iter().any(|other| Arc::ptr_eq(other, caller)) {
                starters.push(caller.clone());
            }
        }
        Self { holders, own, starters }
    }

    pub fn own(&self) -> &Arc<Caller> {
        &self.own
    }

    /// What all of them come to together.
    fn judge(&self, mode: Mode, wish: Wish<'_>, networks: &[Subnet]) -> Found<'_> {
        let mut is_unsaid = None;
        for caller in self.starters.iter().chain([&self.own]) {
            match mode.decide(caller.says(wish, networks), caller.program.comes_with_the_system()) {
                Decision::Yes => {}
                Decision::No => return Found::No(caller),
                Decision::Ask => is_unsaid = is_unsaid.or(Some(caller)),
            }
        }
        is_unsaid.map_or(Found::Yes, Found::Ask)
    }

    /// For whom this port of the program is open: for whom all of them are. The error is who the user has to be asked about
    /// first.
    pub(super) fn entrance(&self, mode: Mode, port: u16, protocol: Protocol) -> Result<Open, &Arc<Caller>> {
        let (mut open, mut is_unsaid) = (Open::EVERYBODY, None);
        for caller in self.starters.iter().chain([&self.own]) {
            match mode.decide_entrance(caller.says_of_entrance(port, protocol), caller.program.comes_with_the_system()) {
                Some(own) => open = Open { local: open.local && own.local, internet: open.internet && own.internet },
                None => is_unsaid = is_unsaid.or(Some(caller)),
            }
        }
        match is_unsaid {
            // Whatever is said about this one, nobody comes in.
            Some(caller) if open != Open::default() => Err(caller),
            _ => Ok(open),
        }
    }

    /// The same as the rules and the permissions are now, for a program that waits for others already. Nobody is asked.
    pub fn is_open_to(&self, port: u16, protocol: Protocol) -> Open {
        let rights = self.holders.rights();
        if !rights.system && !rights.may.has(Word::NetworkListen) {
            return Open::default();
        }
        self.entrance(firewall::mode(), port, protocol).unwrap_or_default()
    }

    /// Whether a connection that was allowed once may stay, as the rules are now. `names` are those that it was judged by.
    pub fn still_goes(&self, address: IpAddress, port: u16, protocol: Protocol, names: &[Name]) -> bool {
        let rights = self.holders.rights();
        if !rights.system && !rights.may.has(Word::Network) {
            return false;
        }
        // Without memory for the names nobody knows whether one of them was forbidden.
        let Ok(mut names) = room::gather(names.iter().cloned()) else {
            return false;
        };
        let Ok(newer) = self.own.names_of(address) else {
            return false;
        };
        for name in newer {
            if !names.contains(&name) && room::push(&mut names, name).is_err() {
                return false;
            }
        }
        let wish = Wish { goal: Goal::Address { address, names: &names }, port: Some(port), protocol: Some(protocol) };
        matches!(self.judge(firewall::mode(), wish, &networks()), Found::Yes)
    }

    /// Who is asked about `caller`, as the panel shows him.
    pub(super) fn asking(&self, caller: &Caller) -> Asking {
        let shown = |caller: &Caller| String::from(tr_name(caller.program.name()));
        let other = match self.starters.last() {
            // Who has started it may go there already.
            Some(starter) if core::ptr::eq(caller, Arc::as_ptr(&self.own)) => Some(Other::Starter(shown(starter))),
            Some(_) => Some(Other::Started(shown(&self.own))),
            None => None,
        };
        Asking {
            program: shown(caller),
            icon: caller.icon,
            file: caller.file.clone(),
            maker: caller.identity.as_ref().and_then(maker_of),
            other,
        }
    }
}

/// The networks that the computer is in.
fn networks() -> Vec<Subnet> {
    let now = net::info();
    now.address.map(|address| Subnet { address: IpAddress::V4(address), prefix: now.prefix }).into_iter().collect()
}

/// Whether nobody has to be asked for these permissions, because the firewall asks about the network whenever the program
/// wants to go somewhere: they are about nothing else, and the note names no servers that a yes would be for.
pub(super) fn is_left_to_the_firewall(process: &Process, asks: Asks) -> bool {
    asks.without(Word::Network).without(Word::NetworkListen).is_empty() && process.standing().reaches().is_empty()
}

/// Fails unless the program may go there. If nobody has said anything about that, the user is asked. `port` and
/// `protocol` are there if the program has said which.
pub fn go(process: &Process, to: To<'_>, port: Option<u16>, protocol: Option<Protocol>) -> Result<Pass, Error> {
    let standing = process.standing();
    let way = standing.way();
    loop {
        // Before everything that is judged: whatever changes from here on is another change.
        let change = firewall::changes();
        let mode = firewall::mode();
        // The permission to use the network at all. What of it is still to be asked goes with the answer for the firewall.
        let mut open = Asks::NONE;
        match rules::word(&super::asker(process, &users::view()), Word::Network) {
            Verdict::Yes => {}
            Verdict::AskFirst(asks) if mode == Mode::Ask => {
                if is_left_to_the_firewall(process, asks) {
                    open = asks;
                } else {
                    super::permission(process, Word::Network)?;
                    continue;
                }
            }
            // Nobody is asked in the other modes, and nobody has allowed it.
            Verdict::AskFirst(_) => return Err(refused(process, way.own(), attempt(way, to, port, protocol))),
            // This is no question any more: it says why not.
            Verdict::No(_) => return Err(super::permission(process, Word::Network).err().unwrap_or(Error::NotAllowed)),
        }
        let networks = networks();
        let names = match to {
            To::Name(_) => Vec::new(),
            To::Address(address) => way.own.names_of(address).map_err(|NoMemory| Error::NoMemory)?,
        };
        let goal = match to {
            To::Name(name) => Goal::Name(name),
            To::Address(address) => Goal::Address { address, names: &names },
        };
        let about = match way.judge(mode, Wish { goal, port, protocol }, &networks) {
            Found::Yes if open.is_empty() => return Ok(Pass { change, names }),
            // Somebody has allowed it this server, and nobody the network.
            Found::Yes => {
                super::permission(process, Word::Network)?;
                continue;
            }
            Found::No(caller) => return Err(refused(process, caller, attempt(way, to, port, protocol))),
            Found::Ask(caller) => caller,
        };
        if net::info().state != State::Connected {
            return Err(Error::NoNetwork);
        }
        if standing.noes() >= MOST_NOES || guard::is_locked() {
            return Err(refused(process, about, attempt(way, to, port, protocol)));
        }
        let Some(_turn) = about.turn() else {
            about.wait_for_the_other(process)?;
            continue;
        };
        // It may have been answered in the moment before the turn was this one's.
        if firewall::changes() != change {
            continue;
        }
        let host = match (to, names.first()) {
            (To::Name(name), _) | (To::Address(_), Some(name)) => Host::Name(name.clone()),
            (To::Address(address), None) => Host::Address(address),
        };
        let address = if let To::Address(address) = to { Some(address) } else { None };
        let asked = Asked::new(host, address, port, &networks);
        let question = Question::Server { by: Box::new(way.asking(about)), to: asked.clone() };
        let what = |choice| match (choice, asked.is_local) {
            (Choice::All, true) => "all devices in the own network",
            (Choice::All, false) => "all of the Internet",
            (Choice::No | Choice::This, true) => "a device in the own network",
            (Choice::No | Choice::This, false) => "a server",
        };
        if !ask(process, about, question, open, &|choice| asked.rule(choice), &what)? {
            return Err(refused(process, about, attempt(way, to, port, protocol)));
        }
    }
}

/// Asks the user a question of the firewall about `caller`, and keeps what he says. `open` is what nobody has said
/// anything about the permissions of the program itself, `rule` what an answer comes to, and `what` how the log
/// calls it. Returns `false` if nobody has answered.
pub(super) fn ask(
    process: &Process,
    caller: &Arc<Caller>,
    question: Question,
    open: Asks,
    rule: &dyn Fn(Choice) -> Rule,
    what: &dyn Fn(Choice) -> &'static str,
) -> Result<bool, Error> {
    let standing = process.standing();
    let way = standing.way();
    let mut said = None;
    firewall::asks();
    guard::ask(question, &|| process.is_killed(), |answer| {
        said = match answer {
            Answer::Reach { choice, for_now } => Some((*choice, *for_now)),
            _ => Some((Choice::No, true)),
        };
        Judged::Taken
    });
    let Some((choice, is_for_now)) = said else {
        // Whoever starts programs and ends them while they ask could go on with that for ever. If the system has taken
        // the question back, that is nobody's no: when somebody is there again, the program may ask.
        if process.is_killed() {
            standing.has_heard_no();
            return Err(Error::Interrupted);
        }
        return Ok(false);
    };
    let is_yes = choice != Choice::No;
    let is_own = Arc::ptr_eq(caller, way.own());
    // A no is about this server, or this port. Whether the program may use the network is still open, and nobody is asked
    // that before it wants something else there.
    let answered = (is_yes && is_own && !open.is_empty()).then_some(Answered { about: open, may: open });
    let keep = |answered| caller.keep(rule(choice), answered, is_for_now);
    let is_kept = match answered {
        Some(answered) => standing.keep(answered, |all| keep(Some(all))),
        None => keep(None),
    };
    if !is_yes {
        standing.has_heard_no();
    }
    let what = what(choice);
    let until = if is_kept { "" } else { ", until it ends" };
    // The answer may be about the one that has started this one.
    let name = match is_own {
        true => String::from(process.name()),
        false => format!("{}, which has started {}", caller.program.name(), process.name()),
    };
    if is_yes {
        log_info!("Allowed {name} (program {}): {what}{until}", process.id());
    } else {
        log_info!("Refused {name} (program {}): {what}{until} (the user has said no)", process.id());
    }
    Ok(true)
}

/// Where a program wanted to go, for the list of what was refused.
fn attempt(way: &Way, to: To<'_>, port: Option<u16>, protocol: Option<Protocol>) -> Attempt {
    let (host, address) = match to {
        To::Name(name) => (Some(name.to_string()), None),
        To::Address(address) => (way.own.names_of(address).unwrap_or_default().first().map(ToString::to_string), Some(address)),
    };
    Attempt {
        host,
        address,
        port: port.unwrap_or(0),
        kind: match protocol {
            Some(Protocol::Tcp) => duffos_abi::net::TCP as u8,
            Some(Protocol::Udp) => duffos_abi::net::UDP as u8,
            // A name is asked for before anybody says how he wants to go there.
            None if address.is_some() => duffos_abi::net::PING as u8,
            None => 0,
        },
        is_local: address.is_some_and(|address| scope_of(address, &networks()) == Scope::Local),
        has_come_in: false,
    }
}

/// Writes down that `caller` was refused something that this program wanted, and answers the error for it.
fn refused(process: &Process, caller: &Caller, attempt: Attempt) -> Error {
    firewall::kept_out([(caller.program.clone(), attempt, 1)].into());
    process.standing().tell_in_any_case(process, REFUSED);
    Error::Blocked
}

/// The program is told where a name leads that it was allowed to ask for. Fails if there is no memory to remember that.
pub fn has_learned(process: &Process, name: &Name, addresses: &[IpAddress]) -> Result<(), Error> {
    process.standing().way().own.has_learned(name, addresses).map_err(|NoMemory| Error::NoMemory)?;
    // What is open to one of these addresses is judged by this name as well from now on.
    firewall::look_again();
    Ok(())
}
