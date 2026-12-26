//! The zone the clock stands in, and what the clock inside the computer is ahead of
//! universal time.
//!
//! How the one follows from the other is reckoned in `duffos_net::clock`, and what
//! the registry holds about it is in `duffos_registry::clock`. This module keeps
//! the state of the running system, with or without a network adapter: it takes
//! what the user chooses, what a time server says and what is set by hand, and puts
//! what is learnt about the clock of the computer into the registry, so that the
//! next start knows it also without a network.
//!
//! The clock of the computer is not written when summer time comes or goes. A
//! computer that was off that night has the right time all the same, and one that
//! was turned off in the middle of the change does not do it twice.

use duffos_net::clock::{Clock, TimeZone};
use duffos_net::places::Place;
use duffos_net::time::Zone;
use duffos_registry::clock as stored;
use duffos_registry::network;

use super::clock;
use crate::klog::log_info;
use crate::registry;
use crate::sync::SpinLock;
use crate::task::{self, TaskId};

const HOUR_S: i64 = 60 * 60;
/// The longest that [`tick`] waits for a change of the clocks: the clock may be set,
/// and then it comes at another time.
const LONGEST_MS: u64 = HOUR_S as u64 * 1000;

/// What was so when [`tick`] looked at it last.
#[derive(Clone, Copy)]
struct Looked {
    place: &'static Place,
    utc: i64,
    zone: Zone,
}

struct State {
    clock: Clock,
    /// The registry has been read.
    settled: bool,
    /// What the clock of the computer is ahead is not in the registry yet.
    unsaved: bool,
    looked: Option<Looked>,
}

static STATE: SpinLock<State> = SpinLock::new(
    "clock-zone",
    State {
        clock: Clock {
            zone: TimeZone::Automatic,
            keeps_local: false,
            ahead: None,
        },
        settled: false,
        unsaved: false,
        looked: None,
    },
);

/// The zone that is chosen, and what is known about the clock of the computer.
pub(super) fn now() -> Clock {
    STATE.lock().clock
}

/// Takes what somebody has found out about the clock of the computer, of which `known` was
/// known before. It goes to the registry soon: whoever calls may hold what the disk needs.
fn take(clock: Clock, known: Option<Zone>) {
    let news = clock.ahead.is_some() && clock.ahead != known;
    {
        let mut state = STATE.lock();
        state.clock = clock;
        state.unsaved |= news;
    }
    if news {
        task::wake_soon(TaskId::KERNEL);
    }
}

/// Reads what the registry has about the zone: at the start, and after a change to the
/// system's branch. Another place leaves the clock as it stands, unless the network
/// says what time it is.
pub fn settings_changed() {
    let value = |key: &str| registry::read(key).ok().flatten();
    let mut clock = stored::read(network::read(value).0.zone, value);
    let stored = clock.ahead;
    let (before, settled) = {
        let mut state = STATE.lock();
        if state.unsaved {
            clock.ahead = state.clock.ahead;
        }
        (state.clock, core::mem::replace(&mut state.settled, true))
    };
    let moved = settled && clock.zone != before.zone;
    if clock.is_reckoned()
        && (moved || clock.ahead.is_none())
        && let Some(computer) = clock::of_the_computer()
    {
        match clock::from_network() {
            Some(utc) => clock.learn(computer, utc),
            None => clock.make_it_show(before.read(computer).shown, computer),
        }
    }
    take(clock, stored);
}

/// A time server says that it is `utc` while the clock of the computer shows `computer`.
pub(super) fn learn(computer: i64, utc: i64) {
    let mut clock = now();
    let known = clock.ahead;
    clock.learn(computer, utc);
    take(clock, known);
}

/// The clock of the computer was set by hand to `shown`, which is what the clocks of the
/// place show.
pub(super) fn set_by_hand(shown: i64) {
    let mut clock = now();
    let known = clock.ahead;
    clock.make_it_show(shown, shown);
    take(clock, known);
}

/// Does what is due: puts what was learnt into the registry, and says when the clocks
/// have changed. Returns how long there is nothing more to do, in milliseconds. For the
/// kernel's own task, which holds no lock then.
pub fn tick() -> Option<u64> {
    let (clock, unsaved) = {
        let mut state = STATE.lock();
        (state.clock, core::mem::take(&mut state.unsaved))
    };
    if unsaved && let Some(ahead) = clock.ahead {
        let (key, value) = stored::ahead_value(ahead);
        // What cannot be written is in use all the same, and the log has said so.
        let _ = registry::write(key, value);
    }
    let TimeZone::Place(place) = clock.zone else {
        STATE.lock().looked = None;
        return None;
    };
    let utc = clock::utc().and_then(|utc| i64::try_from(utc).ok())?;
    let zone = place.zone_at(utc);
    let before = STATE.lock().looked.replace(Looked { place, utc, zone });
    if let Some(before) = before
        && before.place == place
        && before.zone != zone
        // Otherwise the clock has jumped, and nothing has changed in the place.
        && (before.utc..=before.utc + 2 * HOUR_S).contains(&utc)
    {
        log_info!("The clocks have changed in {}: they are {zone} from universal time now, {} before", place.name(), before.zone);
    }
    let (change, _) = place.next_change(utc)?;
    Some(LONGEST_MS.min((change - utc).unsigned_abs() * 1000))
}
