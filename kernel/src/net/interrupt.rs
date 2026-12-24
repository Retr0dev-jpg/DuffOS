//! The interrupt of the network adapter: what is the same for every driver.
//!
//! A driver says what is done with the registers of its adapter ([`Causes`]);
//! who is called when it interrupts, whom that wakes, and what happens if no
//! interrupt arrives is here. There is one adapter at most that interrupts,
//! for DuffOS uses one.

use alloc::boxed::Box;

use super::adapter::Place;
use crate::drivers::pci;
use crate::irq::{self, Interrupts, Kinds, Mode};
use crate::klog::log_warn;
use crate::sync::{Signal, SpinLock};
use crate::time;

/// How long the first interrupt may take, which the adapter is asked for.
const TIMEOUT_MS: u64 = 100;

/// Why an adapter interrupts, and how it is told what it may interrupt for.
pub trait Causes: Send {
    /// Asks the adapter for an interrupt, which it has from now on to send in
    /// this way whenever there is something for the network to look at.
    fn ask(&self, mode: Mode);
    /// Called when it has interrupted, with interrupts masked. Takes the
    /// causes from the adapter, which sends nothing more before that. `false`
    /// if there are none.
    fn take(&self) -> bool;
    /// Has the adapter not interrupt any more.
    fn mask(&self);
}

/// Those of the adapter that interrupts, for the handler.
static CAUSES: SpinLock<Option<Box<dyn Causes>>> = SpinLock::new("network-interrupt", None);
/// It has interrupted.
static INTERRUPTED: Signal = Signal::new();
/// Whether it does, for the timer.
static INTERRUPTS: SpinLock<Interrupts> = SpinLock::new("network-interrupts", Interrupts::NONE);

/// Whether the adapter interrupts, so that nobody else has to look at it. That can be
/// over at any time if it is on a line.
pub fn arrives() -> bool {
    let interrupts = *INTERRUPTS.lock();
    interrupts.arrive()
}

/// Takes the causes from the adapter and has the network's task look. A frame
/// that comes in between has not been missed: the task looks after this.
fn on_interrupt(_context: usize) -> bool {
    let interrupted = CAUSES.lock().as_ref().is_some_and(|causes| causes.take());
    if interrupted {
        INTERRUPTED.raise();
        super::kick();
    }
    interrupted
}

/// Has the adapter at `place`, which runs, interrupt in one of the ways of
/// `kinds`, and returns which it is.
///
/// That an adapter can send messages does not mean that they arrive: that is up
/// to the chipset and what the firmware has made of it. So it is asked for one.
/// If none comes, the adapter is left as it was, and the timer looks at it.
pub fn begin(place: Place, kinds: Kinds, causes: impl Causes + 'static) -> Mode {
    let Place::Pci(location) = place;
    let Some(device) = pci::device_at(location) else {
        return Mode::Polled;
    };
    *CAUSES.lock() = Some(Box::new(causes));
    let irq = irq::attach("network adapter", device, kinds, on_interrupt, 0);
    let mode = irq.mode();
    if mode != Mode::Polled {
        if let Some(causes) = CAUSES.lock().as_ref() {
            causes.ask(mode);
        }
        if INTERRUPTED.wait(TIMEOUT_MS) {
            *INTERRUPTS.lock() = irq.interrupts();
            return mode;
        }
    }
    end();
    irq::detach(irq);
    if mode != Mode::Polled {
        log_warn!(
            "Network adapter at {place} — an interrupt by {mode} that it was asked for did not arrive; it is looked at {} times a second instead",
            time::TICK_HZ
        );
    }
    Mode::Polled
}

/// Has the adapter not interrupt any more. A driver calls this before it stops
/// its adapter; one that does not interrupt is not touched.
pub fn end() {
    let causes = CAUSES.lock().take();
    if let Some(causes) = causes {
        causes.mask();
    }
}
