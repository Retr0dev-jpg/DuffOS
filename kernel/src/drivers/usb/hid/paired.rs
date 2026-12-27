//! Keyboards, mice and the like that are connected by Bluetooth.
//!
//! What they send are the same reports that come over USB, and the same is made of them here: the same
//! readers, the same layout and lock keys, the same repetition of a key that is held down, and the
//! same queue at the end. So nothing behind that has to know how a keyboard is
//! connected: it types into the panel that asks who signs in, it unlocks, and whatever counts
//! as somebody being there counts here as well.
//!
//! [`crate::bluetooth`] says who is there. Its task hands the reports over, and only those of
//! devices that are paired and whose connection is encrypted.

use alloc::boxed::Box;
use alloc::vec::Vec;

use duffos_hid::{ControlReader, KeyMap, KeyReader, PointerReader, Role, TouchReader};

use super::{KeyboardState, Keys, MediaKeys, Pointing, layout};
use crate::input;
use crate::sync::SpinLock;
use crate::time;

/// What is kept about a device that is connected.
struct Paired {
    /// Its address, as a number.
    address: u64,
    keyboard: Option<KeyboardState>,
    /// Where the lights of its lock keys are in what is sent to it, if it has any.
    lights: Option<KeyMap>,
    pointing: Vec<Pointing>,
    media_keys: Option<MediaKeys>,
}

impl Paired {
    fn new(address: u64, roles: Vec<Role>) -> Self {
        let mut device = Self { address, keyboard: None, lights: None, pointing: Vec::new(), media_keys: None };
        for role in roles {
            match role {
                Role::Keyboard(map) => {
                    device.lights = map.has_lights().then(|| map.clone());
                    device.keyboard = Some(KeyboardState::new(Keys::Described(KeyReader::new(map)), device.lights.is_some()));
                }
                Role::Mouse(map) | Role::Tablet(map) => device.pointing.push(Pointing::Described(PointerReader::new(map))),
                Role::TouchScreen(map) => device.pointing.push(Pointing::Touch(Box::new(TouchReader::new(map)))),
                Role::Controls(map) => device.media_keys = Some(MediaKeys::new(ControlReader::new(map))),
                // It is a mouse as well, as long as nobody tells it to report fingers.
                Role::Touchpad(_) => {}
            }
        }
        device
    }

    /// Lets go of everything that is held down.
    fn release_all(&mut self) {
        if let Some(keyboard) = self.keyboard.as_mut() {
            keyboard.release_all();
        }
        self.pointing.iter_mut().filter_map(Pointing::release_all).for_each(input::push);
    }

    /// The report that sets the lights of the lock keys, if they have to change.
    fn lights_to_send(&mut self) -> Option<Vec<u8>> {
        let keyboard = self.keyboard.as_mut()?;
        let lights = keyboard.lights_to_show()?;
        keyboard.lights = Some(lights);
        // If it has a number, that stands in front already.
        self.lights.as_ref()?.light_report(layout::led_report(lights)).map(|report| report.bytes)
    }
}

/// The devices that are connected.
static PAIRED: SpinLock<Vec<Paired>> = SpinLock::new("paired-input", Vec::new());

/// Uses a device that is connected from now on. Returns a report that it has to be sent.
pub fn add(address: u64, roles: Vec<Role>) -> Option<Vec<u8>> {
    let mut device = Paired::new(address, roles);
    let lights = device.lights_to_send();
    remove(address);
    PAIRED.lock().push(device);
    lights
}

/// Takes a report of a device and turns it into input events. Returns a report that the device
/// has to be sent: the lights have to follow a lock key.
pub fn report(address: u64, bytes: &[u8]) -> Option<Vec<u8>> {
    let mut devices = PAIRED.lock();
    let device = devices.iter_mut().find(|device| device.address == address)?;
    device.pointing.iter_mut().filter_map(|pointing| pointing.report(bytes)).for_each(input::push);
    if let Some(keys) = device.media_keys.as_mut() {
        keys.report(bytes);
    }
    device.keyboard.as_mut()?.report(bytes);
    device.lights_to_send()
}

/// Does not use a device any more, and lets go of what is held down on it.
pub fn remove(address: u64) {
    PAIRED.lock().retain_mut(|device| {
        let is_it = device.address == address;
        if is_it {
            device.release_all();
        }
        !is_it
    });
}

/// Presses the keys again that are held down long enough to repeat. Called by the system
/// tick.
pub(super) fn repeat_keys() {
    let now = time::uptime_ms();
    for device in PAIRED.lock().iter_mut() {
        if let Some(keyboard) = device.keyboard.as_mut() {
            keyboard.repeat(now);
        }
        if let Some(keys) = device.media_keys.as_mut() {
            keys.repeat(now);
        }
    }
}

/// Whether a key is held down that [`repeat_keys`] has to press again.
pub(super) fn wants_the_tick() -> bool {
    PAIRED.lock().iter().any(|device| {
        device.keyboard.as_ref().is_some_and(|keyboard| keyboard.typematic.is_held())
            || device.media_keys.as_ref().is_some_and(|keys| keys.typematic.is_held())
    })
}
