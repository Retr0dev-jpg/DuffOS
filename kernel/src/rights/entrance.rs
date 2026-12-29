//! Who may come to a program over the network: the firewall, on the way in.
//!
//! A program that waits for others at a port has the permission `network-listen`. For whom the port is open is another
//! question, which the user is asked when the program begins to wait there ([`opens`]). His answers are rules like
//! those for the way out ([`super::reach`]), and whoever has started the program is judged with it here as well.
//!
//! The program is not told what the answer was. It gets its socket in any case, and whoever knocks finds a port that is
//! closed, as if nobody waited there. When the user says something else, the door opens or closes at once, for what waits
//! and for whoever has come in ([`crate::net::sockets`]).
//!
//! # Home or public
//!
//! In a public network nobody comes in, whatever the rules say. A network that nobody has said anything about is one. So
//! that is asked here too, when it matters for the first time: right after a program may be reached that waits for
//! others, and not when a cable is plugged in ([`ask_about_the_network`]). It is a matter of the whole computer, and an
//! administrator says it. If somebody else is signed in, nobody is asked and the network stays public.

use alloc::boxed::Box;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_abi::Error;
use duffos_guard::asks::{Asks, Word};
use duffos_guard::firewall::{Mode, Network, Place, network_name};
use duffos_guard::panel::{Answer, Question, Verdict as Judged};
use duffos_guard::reach::{Choice, Open, Protocol, for_entrance};
use duffos_guard::rules::{self, Verdict};
use duffos_registry::Value;

use super::reach::{MOST_NOES, ask, is_left_to_the_firewall};
use super::standing::{Turn, WAIT_STEP_MS};
use crate::gui::desktop::guard;
use crate::klog::{log_info, log_warn};
use crate::net::{firewall, whereabouts};
use crate::user::Process;
use crate::{registry, task, users};

/// What stands in the log behind the name of a program that nobody can come to, though it waits for others.
const CLOSED: &str = "connections from others, by the firewall";

/// For whom a port of a program is open.
#[derive(Clone, Copy)]
pub struct Door {
    pub open: Open,
    /// [`firewall::changes`] when that was judged.
    pub change: u64,
}

/// So many networks one program can have the user asked about in a row, while the computer goes from one to the next.
const MOST_NETWORKS: usize = 3;

/// The user is asked what kind of network this is.
static IS_ASKING: AtomicBool = AtomicBool::new(false);

/// Finds out for whom this port of the program is to be open. If nobody has said anything about that, the user is asked.
/// Fails only if the program may not wait for others at all.
pub fn opens(process: &Process, port: u16, protocol: Protocol) -> Result<Door, Error> {
    let standing = process.standing();
    let way = standing.way();
    let closed = |change| {
        standing.tell_in_any_case(process, CLOSED);
        Ok(Door { open: Open::default(), change })
    };
    let door = loop {
        // Before everything that is judged: whatever changes from here on is another change.
        let change = firewall::changes();
        let mode = firewall::mode();
        // The permission to wait for others at all. What of it is still to be asked goes with the answer for the firewall.
        let mut unsaid = Asks::NONE;
        match rules::word(&super::asker(process, &users::view()), Word::NetworkListen) {
            Verdict::Yes => {}
            Verdict::AskFirst(asks) if mode == Mode::Ask => {
                if is_left_to_the_firewall(process, asks) {
                    unsaid = asks;
                } else {
                    super::permission(process, Word::NetworkListen)?;
                    continue;
                }
            }
            // Nobody is asked in the other modes, and nobody has allowed it.
            Verdict::AskFirst(_) => return closed(change),
            // This is no question any more: it says why not.
            Verdict::No(_) => return Err(super::permission(process, Word::NetworkListen).err().unwrap_or(Error::NotAllowed)),
        }
        let caller = match way.entrance(mode, port, protocol) {
            Ok(open) if open == Open::default() => return closed(change),
            Ok(open) if unsaid.is_empty() => break Door { open, change },
            // Somebody has opened this port, and nobody has allowed the program to wait for others.
            Ok(_) => {
                super::permission(process, Word::NetworkListen)?;
                continue;
            }
            Err(caller) => caller,
        };
        if standing.noes() >= MOST_NOES || guard::is_locked() {
            return closed(change);
        }
        let Some(_turn) = caller.turn() else {
            caller.wait_for_the_other(process)?;
            continue;
        };
        // It may have been answered in the moment before the turn was this one's.
        if firewall::changes() != change {
            continue;
        }
        let question = Question::Entrance { by: Box::new(way.asking(caller)), port, protocol };
        let what = |choice| match choice {
            Choice::This => "connections from the own network",
            Choice::All => "connections from anywhere",
            Choice::No => "connections from others",
        };
        if !ask(process, caller, question, unsaid, &|choice| for_entrance(port, protocol, choice), &what)? {
            return closed(change);
        }
    };
    ask_about_the_network(process)?;
    Ok(door)
}

/// Whether whoever is signed in may say something for the whole computer.
fn is_an_administrator_here() -> bool {
    !users::view().has_accounts() || users::signed_in().is_some_and(|user| users::is_administrator(user.number))
}

/// Has the user say whether the network is one at home, if nobody has and it can be said. Others may come to the program
/// if it is.
fn ask_about_the_network(process: &Process) -> Result<(), Error> {
    if firewall::mode() != Mode::Ask || !is_an_administrator_here() || guard::is_locked() {
        return Ok(());
    }
    let _turn = loop {
        if let Some(turn) = Turn::take(&IS_ASKING) {
            break turn;
        }
        // The answer to another program is one for this one as well.
        while IS_ASKING.load(Ordering::Acquire) {
            if process.is_killed() {
                return Err(Error::Interrupted);
            }
            task::sleep_ms(WAIT_STEP_MS);
        }
    };
    for _ in 0..MOST_NETWORKS {
        whereabouts::wait_for_the_router(&|| process.is_killed());
        let Some(place) = whereabouts::here().and_then(|here| here.place) else {
            return Ok(());
        };
        if whereabouts::said_about(place).is_some() {
            return Ok(());
        }
        // The question is about the network it names. In another one an answer to it would be one about the wrong one.
        let is_elsewhere = || whereabouts::here().and_then(|here| here.place) != Some(place);
        let mut said = None;
        firewall::asks();
        guard::ask(Question::Network { network: place.shown() }, &|| process.is_killed() || is_elsewhere(), |answer| {
            said = Some(if *answer == Answer::Yes { Network::Home } else { Network::Public });
            Judged::Taken
        });
        if let Some(kind) = said {
            keep(place, kind);
        }
        if process.is_killed() {
            return Err(Error::Interrupted);
        }
        if said.is_some() || guard::is_locked() || !is_elsewhere() {
            break;
        }
    }
    Ok(())
}

/// Writes down what the user has said about a network.
fn keep(place: Place, kind: Network) {
    log_info!("The network is {} (the user has said so)", if kind == Network::Home { "one at home" } else { "a public one" });
    let value = (place.key(), Value::Text(String::from(network_name(kind))));
    if let Err(error) = registry::replace_together([value].into(), &[], "what kind of network this is") {
        // It is a public one until somebody can say so again.
        log_warn!("Firewall — there is no room for what the user has said about the network ({error}); it stays a public one");
    }
}
