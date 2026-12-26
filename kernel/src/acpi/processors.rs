//! What the tables of the firmware say about the processors: how each can rest (`_CST`).
//!
//! The firmware names the good ways only to a system that has said that it knows how to
//! use them. That comes first, for each processor; the tables with the ways may only be loaded
//! then. What comes out is one list for all: those ways that every processor has which says
//! something. Some tables describe more processors than are there, and some have the list at
//! the first one alone.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_aml::{self as aml, NodeId, Role};
use duffos_kcore::idle::{Enter, Rest, Rests};

use super::firmware::is_there;
use super::interpreter::{Firmware, ask};

/// What the system knows how to use, by the bits that Intel has laid down for it: `hlt` for
/// C1, and that each processor rests by itself, in C1 and deeper.
const RESTS_ALONE: u32 = 1 << 1 | 1 << 3 | 1 << 4;
/// And `mwait` for C1 and for the others.
const USES_MWAIT: u32 = 1 << 8 | 1 << 9;

/// What the tables have said.
pub struct Named {
    pub rests: Rests,
    /// How many processors have said something.
    pub processors: usize,
    /// Some of the ways begin with a look at a port, which DuffOS does not do.
    pub some_need_a_port: bool,
    /// What went wrong first.
    pub fault: Option<String>,
}

/// Asks the tables how the processors can rest, which do or do not have `mwait`. They are told
/// once what the system knows, when this `is_first`. `None` if nobody runs the tables.
pub fn ask_for_rests(has_mwait: bool, is_first: bool) -> Option<Named> {
    ask(move |Firmware { machine, host, .. }| {
        let mut named = Named { rests: Rests::HALT, processors: 0, some_need_a_port: false, fault: None };
        let able = if has_mwait { RESTS_ALONE | USES_MWAIT } else { RESTS_ALONE };
        let all: Vec<NodeId> = machine.devices().collect();
        for processor in all {
            if machine.role(host, processor) != Role::Processor || !is_there(machine, host, processor) {
                continue;
            }
            let told = if is_first { machine.tell_processor(host, processor, able).err() } else { None };
            if machine.child(processor, "_CST").is_none() {
                continue;
            }
            let states = machine.idle_states(host, processor);
            let fault = states.as_ref().err().cloned().or(told);
            named.fault = named.fault.or(fault.map(|error| error.to_string()));
            let Ok(states) = states else { continue };
            named.some_need_a_port |= states.iter().any(|state| matches!(state.enter, aml::Enter::Port(_)));
            let own = Rests::new(states.into_iter().filter_map(rest));
            named.rests = if named.processors == 0 { own } else { named.rests.both(&own) };
            named.processors += 1;
        }
        named
    })
}

/// What a way of the tables is here, if it is one that is used.
fn rest(state: aml::IdleState) -> Option<Rest> {
    let enter = match state.enter {
        aml::Enter::Halt => Enter::Halt,
        aml::Enter::Mwait(number) => Enter::Mwait(number),
        aml::Enter::Port(_) => return None,
    };
    Some(Rest { enter, depth: state.depth, latency_us: state.latency_us })
}
