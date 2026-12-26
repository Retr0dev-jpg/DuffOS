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

use duffos_net::clock::{Clock, Keeper, TimeZone};
use duffos_net::places::Place;
use duffos_net::time::Zone;
use duffos_registry::clock as stored;
use duffos_registry::network;

use super::clock;
use crate::klog::log_info;
use crate::registry;
use crate::sync::{Mutex, SpinLock};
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
    keeper: Keeper,
    looked: Option<Looked>,
}

static STATE: SpinLock<State> = SpinLock::new(
    "clock-zone",
    State {
        keeper: Keeper::new(),
        looked: None,
    },
);

/// Held from the first value that is read to the clock that is made of them: of two changes
/// at the same time, the clock with the older values could else be the one that stays.
static SETTLING: Mutex<()> = Mutex::new("clock-settings", ());

/// The zone that is chosen, and what is known about the clock of the computer.
pub(super) fn now() -> Clock {
    STATE.lock().keeper.clock()
}

/// Has the keeper of the clock hear something. If something is due then, [`tick`] does it
/// soon: whoever calls may hold what the disk needs.
fn tell(news: impl FnOnce(&mut Keeper)) {
    let due = |keeper: &Keeper| (keeper.clock().zone, keeper.to_store());
    let is_due = {
        let keeper = &mut STATE.lock().keeper;
        let before = due(keeper);
        news(keeper);
        due(keeper) != before
    };
    if is_due {
        task::wake_soon(TaskId::KERNEL);
    }
}

/// Reads what the registry has about the zone: at the start, and after a change to the
/// system's branch. Another place leaves the clock as it stands, unless the network
/// says what time it is.
pub fn settings_changed() {
    let _settling = SETTLING.lock();
    let value = |key: &str| registry::read(key).ok().flatten();
    let stored = stored::read(network::read(value).0.zone, value);
    // Nobody else needs to know what the clock of the computer shows.
    let computer = if stored.is_reckoned() { clock::of_the_computer() } else { None };
    let utc = clock::from_network();
    tell(|keeper| keeper.settings_are(stored, computer, utc));
}

/// A time server says that it is `utc` while the clock of the computer shows `computer`.
pub(super) fn learn(computer: i64, utc: i64) {
    tell(|keeper| keeper.learn(computer, utc));
}

/// The clock of the computer was set by hand to `shown`, which is what the clocks of the
/// place show.
pub(super) fn set_by_hand(shown: i64) {
    tell(|keeper| keeper.set_by_hand(shown));
}

/// Does what is due: puts what was learnt into the registry, and says when the clocks
/// have changed. Returns how long there is nothing more to do, in milliseconds. For the
/// kernel's own task, which holds no lock then.
pub fn tick() -> Option<u64> {
    let to_store = STATE.lock().keeper.to_store();
    if let Some(ahead) = to_store {
        let (key, value) = stored::ahead_value(ahead);
        // What cannot be written is in use all the same, and the log has said so.
        let _ = registry::write(key, value);
        STATE.lock().keeper.stored(ahead);
    }
    let TimeZone::Place(place) = now().zone else {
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
