//! What the network needs from an adapter, and which adapters there are.
//!
//! The stack does not know the e1000: it sees an [`Adapter`]. Another
//! driver that is to stand beside it implements the trait and gets a line
//! in [`probe`].

use alloc::boxed::Box;
use alloc::string::String;
use core::fmt::Write;

use duffos_kcore::e1000;
use duffos_net::{Counters, Link, Mac};

use crate::drivers::e1000::E1000;
use crate::drivers::pci::{self, Device, Location};
use crate::irq::Mode;
use crate::klog::{log_fail, log_info, log_ok};

/// The class and subclass of an Ethernet controller.
const CLASS_NETWORK: u8 = 0x02;

/// A byte of memory that says whether a frame waits in an adapter: one of
/// the bits of `mask` is set in it then. The timer looks at it a hundred
/// times a second, without a lock and without touching the adapter.
#[derive(Clone, Copy)]
pub struct Peek {
    pub address: u64,
    pub mask: u8,
}

/// A network adapter that runs.
pub trait Adapter: Send {
    /// What the adapter is: "Intel 82540EM Gigabit Ethernet".
    fn name(&self) -> &'static str;
    /// Where it is on the PCI bus.
    fn location(&self) -> Location;
    /// Its address on the cable.
    fn mac(&self) -> Mac;
    /// How many descriptors its receive and its transmit ring have.
    fn rings(&self) -> (usize, usize);
    /// What the cable is doing.
    fn link(&mut self) -> Link;
    /// Takes the next frame that came in, if there is one: copies it into
    /// `frame` and returns its length.
    fn receive(&mut self, frame: &mut [u8]) -> Option<usize>;
    /// Whether a frame can be handed to the adapter right now.
    fn can_transmit(&mut self) -> bool;
    /// Hands a frame to the adapter to send. `false` if it has no room.
    fn transmit(&mut self, frame: &[u8]) -> bool;
    /// What went over the cable since the adapter was started.
    fn counters(&mut self) -> Counters;
    /// Where the timer can see that a frame waits.
    fn peek(&self) -> Peek;
    /// Has the adapter interrupt from here on when a frame has come in or the
    /// cable has changed: its handler wakes the network's task
    /// ([`super::kick`]). Returns how it does; if not at all, the timer looks.
    fn interrupts(&mut self) -> Mode {
        Mode::Polled
    }
    /// Stops the adapter for good. `false` if it would not stop.
    fn stop(&mut self) -> bool;
}

/// The name of a device for the log: what it is, and its numbers.
fn numbers(device: &Device) -> String {
    let mut text = String::new();
    let _ = write!(text, "[{:04x}:{:04x}]", device.vendor_id, device.device_id);
    text
}

/// Looks for a network adapter and starts the first one the system knows.
/// Says in the log what it found; `None` if the network cannot be used.
pub fn probe() -> Option<Box<dyn Adapter>> {
    let mut started: Option<Box<dyn Adapter>> = None;
    let mut seen = 0;
    for device in pci::devices().iter().filter(|device| device.class == CLASS_NETWORK) {
        let location = device.location;
        seen += 1;
        let Some(model) = e1000::model(device.vendor_id, device.device_id) else {
            log_info!(
                "Network adapter at {location} is not one DuffOS knows ({} {}); it is not used",
                device.class_name(),
                numbers(device)
            );
            continue;
        };
        if started.is_some() {
            log_info!(
                "Network adapter at {location} ({} {}) is not used: DuffOS uses one adapter, the first it finds",
                model.name,
                numbers(device)
            );
            continue;
        }
        match E1000::start(device, model) {
            Ok(adapter) => {
                log_ok!(
                    "Found network adapter at {location} ({} {}, MAC {})",
                    model.name,
                    numbers(device),
                    adapter.mac()
                );
                started = Some(Box::new(adapter));
            }
            Err(error) => log_fail!("Network adapter at {location} ({}) — {error}", model.name),
        }
    }
    if seen == 0 {
        log_info!("No network adapter found; the network is not used");
    }
    started
}
