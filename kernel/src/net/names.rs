//! Names: asks the name servers which addresses a name stands for.
//!
//! `smoltcp` asks the first name server, again and again for ten seconds,
//! and then the next one. It says "failed" both when a server answered
//! that there is no such name and when it has run out of servers. The two
//! are told apart here by the time it took.
//!
//! Where the computer has a way to addresses of sixteen bytes a name is asked for
//! twice at the same time, once for each kind. It also "fails" if the name has none
//! of one kind. So a name is not known only if both have failed.
//!
//! A program can wait in several calls for one answer, and ask its user in between whether to go
//! on. The questions stay open meanwhile ([`Kept`]): made anew each time they would never get to
//! the second server.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_abi::Error;
use duffos_net::addr::name_ok;
use duffos_net::{IpAddress, Ipv4, Ipv6};
use smoltcp::socket::dns::{self, GetQueryResultError, QueryHandle, StartQueryError};
use smoltcp::wire::{self, DnsQueryType};

use super::{Net, WAITERS, kick, millis, with};
use crate::room;
use crate::task::{self, TaskId};

/// The longest a name is waited for, whatever the asker says.
pub const MAX_WAIT_MS: u64 = 25_000;
/// How long `smoltcp` asks one server before it turns to the next.
const SERVER_MS: u64 = 10_000;
/// A step of the wait.
const STEP_MS: u64 = 20;
/// Whoever has the addresses of one kind waits so long for the others, and longer if there are none of the first. A server that
/// answers one question has got the other one as well, but some never say anything about addresses of sixteen bytes.
const OTHER_KIND_MS: u64 = 300;
const ONLY_KIND_MS: u64 = 2_000;
/// So long questions stay open for whoever has said that he comes back.
const KEPT_MS: u64 = 2_000;

/// Which addresses somebody can do something with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kinds {
    OfFour,
    Both,
}

/// How far it is with one of the two questions.
enum Question {
    /// It is not to be asked, or there was no answer that is of any use.
    Over,
    /// Others are asking. A place comes free when one of them has his answer.
    Waits,
    Asked { handle: QueryHandle, since_ms: u64 },
    Answered(Vec<IpAddress>),
}

pub(super) fn address_of(address: wire::IpAddress) -> IpAddress {
    match address {
        wire::IpAddress::Ipv4(address) => Ipv4(address.octets()).into(),
        wire::IpAddress::Ipv6(address) => Ipv6(address.octets()).into(),
    }
}

/// The two questions about one name.
pub struct Asked {
    name: String,
    /// For the addresses of four bytes, and for the others.
    questions: [Question; 2],
    /// Those of sixteen bytes go first.
    six_first: bool,
    /// A server has said that it knows none of one kind, and did not only stay silent.
    has_said_no: bool,
    /// Until when the second of the two may be answered, once the first was.
    until_ms: u64,
}

impl Asked {
    /// Asks what is to be asked, and takes what has been answered. Returns whether something was asked just now.
    fn look(&mut self, net: &mut Net, now_ms: u64) -> Result<bool, Error> {
        let mut has_asked = false;
        for (question, kind) in self.questions.iter_mut().zip([DnsQueryType::A, DnsQueryType::Aaaa]) {
            let socket = net.sockets.get_mut::<dns::Socket>(net.dns);
            match question {
                Question::Waits => match socket.start_query(net.iface.context(), &self.name, kind) {
                    Ok(handle) => {
                        *question = Question::Asked { handle, since_ms: now_ms };
                        has_asked = true;
                    }
                    Err(StartQueryError::NoFreeSlot) => {}
                    Err(StartQueryError::InvalidName | StartQueryError::NameTooLong) => {
                        *question = Question::Over;
                        return Err(Error::BadArgument);
                    }
                },
                Question::Asked { handle, since_ms } => match socket.get_query_result(*handle) {
                    Ok(addresses) => {
                        self.until_ms = self.until_ms.min(now_ms + OTHER_KIND_MS);
                        let addresses = room::gather(addresses.into_iter().map(address_of));
                        *question = addresses.map_or(Question::Over, Question::Answered);
                    }
                    Err(GetQueryResultError::Pending) => {}
                    Err(GetQueryResultError::Failed) => {
                        // Every server was asked for its full time: nobody answered. Sooner than that, one of them said no.
                        if now_ms.saturating_sub(*since_ms) + 500 < net.servers as u64 * SERVER_MS {
                            self.has_said_no = true;
                            self.until_ms = self.until_ms.min(now_ms + ONLY_KIND_MS);
                        }
                        *question = Question::Over;
                    }
                },
                Question::Over | Question::Answered(_) => {}
            }
        }
        Ok(has_asked)
    }

    /// The addresses, if nothing more is to be waited for.
    fn answer(&mut self, now_ms: u64) -> Option<Result<Vec<IpAddress>, Error>> {
        let is_open = self.questions.iter().any(|question| matches!(question, Question::Waits | Question::Asked { .. }));
        if is_open && now_ms < self.until_ms {
            return None;
        }
        let mut found = self.questions.each_mut().map(|question| match question {
            Question::Answered(addresses) => core::mem::take(addresses),
            _ => Vec::new(),
        });
        if self.six_first {
            found.reverse();
        }
        let [mut first, second] = found;
        if first.is_empty() && second.is_empty() {
            return Some(Err(if self.has_said_no { Error::NameNotKnown } else { Error::TimedOut }));
        }
        first.extend(second);
        Some(Ok(first))
    }

    /// Takes the questions back that are still open.
    fn give_up(&self, net: &mut Net) {
        for question in &self.questions {
            if let Question::Asked { handle, .. } = question {
                net.sockets.get_mut::<dns::Socket>(net.dns).cancel_query(*handle);
            }
        }
    }
}

/// Questions that are open, and for this moment nobody waits.
pub(super) struct Kept {
    program: u32,
    /// The thread that comes back for the answer.
    task: TaskId,
    kinds: Kinds,
    until_ms: u64,
    asked: Asked,
}

impl Net {
    /// Takes the questions back that nobody has come back for.
    pub(super) fn names_upkeep(&mut self, now_ms: u64) {
        self.give_up_names(|kept| kept.until_ms <= now_ms);
    }

    /// Takes the questions of a program back that has ended.
    pub(super) fn forget_names(&mut self, program: u32) {
        self.give_up_names(|kept| kept.program == program);
    }

    fn give_up_names(&mut self, is_over: impl Fn(&Kept) -> bool) {
        while let Some(place) = self.names.iter().position(&is_over) {
            self.names.swap_remove(place).asked.give_up(self);
        }
    }
}

/// The questions about this name, if this thread of the program has asked them a moment ago and can go on waiting for the
/// answer. About another name it wants to know nothing any more then: the questions that can be open at a time are few,
/// and everybody's.
pub fn taken_up(program: u32, name: &str, kinds: Kinds) -> Option<Asked> {
    with(|net| {
        let place = net.names.iter().position(|kept| (kept.program, kept.task) == (program, task::current()))?;
        let kept = net.names.swap_remove(place);
        if kept.kinds == kinds && kept.asked.name == name {
            return Some(kept.asked);
        }
        kept.asked.give_up(net);
        None
    })
    .flatten()
}

/// The addresses of a name, in the order in which they are to be tried. A text that is an address is answered without
/// asking anybody. `asked` is what was [`taken_up`]. `stop` says when the asker is being ended.
///
/// With `goes_on` there are none at all if the time is over and nobody has answered yet: the questions stay open for the
/// next call of the same thread.
pub fn resolve(
    program: u32,
    (name, mut asked): (&str, Option<Asked>),
    kinds: Kinds,
    timeout_ms: u64,
    goes_on: bool,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<IpAddress>, Error> {
    if !name_ok(name) {
        return Err(Error::BadArgument);
    }
    let end = millis() + timeout_ms.min(MAX_WAIT_MS);
    loop {
        WAITERS.enter();
        let now = millis();
        let step = with(|net| {
            let (six_leads_out, six_first) = net.six_leads_out();
            if !net.link.up || net.lease.is_none() && !six_leads_out {
                return Err(Error::NoNetwork);
            }
            if net.servers == 0 {
                return Err(Error::NoNameServer);
            }
            let asked = asked.get_or_insert_with(|| Asked {
                name: String::from(name),
                questions: [Question::Waits, if six_leads_out && kinds == Kinds::Both { Question::Waits } else { Question::Over }],
                six_first,
                has_said_no: false,
                until_ms: u64::MAX,
            });
            let has_asked = asked.look(net, now)?;
            Ok((has_asked, asked.answer(now)))
        });
        let has_run_out = matches!(step, Some(Ok((_, None))));
        let (has_asked, ended) = match step {
            None => (false, Some(Err(Error::NoNetwork))),
            Some(Err(error)) => (false, Some(Err(error))),
            Some(Ok((has_asked, None))) if stop() => (has_asked, Some(Err(Error::Interrupted))),
            Some(Ok((has_asked, None))) if now >= end => (has_asked, Some(Err(Error::TimedOut))),
            Some(Ok(step)) => step,
        };
        if let Some(result) = ended {
            // It is only this wait that is over: the program was told to stop, or it has its time.
            let is_open = has_run_out && matches!(result, Err(Error::TimedOut | Error::Interrupted));
            let mut is_kept = false;
            if let Some(asked) = asked.take() {
                with(|net| {
                    if goes_on && is_open && net.names.try_reserve(1).is_ok() {
                        net.names.push(Kept { program, task: task::current(), kinds, until_ms: now + KEPT_MS, asked });
                        is_kept = true;
                    } else {
                        asked.give_up(net);
                    }
                });
            }
            WAITERS.leave();
            return if is_kept && result == Err(Error::TimedOut) { Ok(Vec::new()) } else { result };
        }
        if has_asked {
            // The question has to get out.
            kick();
        }
        task::wait_timeout(STEP_MS);
    }
}
