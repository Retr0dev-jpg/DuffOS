//! Keyboards, mice and touchpads on another bus than USB, which today is I2C
//! ([`crate::drivers::i2c`]).
//!
//! A device that describes its reports is the same thing wherever it hangs: the same readers, the
//! same layout and lock keys, the same repetition of a key that is held down, and the same queue at
//! the end. How the descriptor and the reports get here is the business of the driver for the bus,
//! and so is whoever looks after the device: an [`Input`] belongs to that one alone, and nobody
//! else calls it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_hid::{ContactMap, ControlReader, KeyMap, KeyReader, LightReport, PadFacts, PointerReader, Role, TouchReader};

use super::{KeyboardState, Keys, MediaKeys, Part, Pointing, layout, part_of};
use crate::input;
use crate::touchpad::Pad;

/// The driver for a part of a device on an I2C bus, as the log calls it.
fn driver_on_i2c(part: Part) -> &'static str {
    match part {
        Part::Keyboard => "I2C keyboard driver",
        Part::Mouse => "I2C mouse driver",
        Part::Tablet => "I2C tablet driver",
        Part::TouchScreen => "I2C touch screen driver",
        Part::Touchpad => part.driver(),
        Part::MediaKeys => "I2C media key driver",
    }
}

/// What is kept about a device that is in use.
pub struct Input {
    /// What it is used as, with what the log says about that.
    parts: Vec<(Part, String)>,
    keyboard: Option<KeyboardState>,
    /// Where the lights of its lock keys are in what is sent to it, if it has any.
    lights: Option<KeyMap>,
    pointing: Vec<Pointing>,
    touchpad: Option<Pad>,
    media_keys: Option<MediaKeys>,
}

impl Input {
    /// A device with these roles. If one of them is that of a touchpad it is given back: such a
    /// device plays a mouse until it was set up, and then [`Self::use_touchpad`] follows.
    pub fn new(roles: Vec<Role>) -> (Self, Option<ContactMap>) {
        let mut device = Self { parts: Vec::new(), keyboard: None, lights: None, pointing: Vec::new(), touchpad: None, media_keys: None };
        let mut pad = None;
        for role in roles {
            device.parts.extend(part_of(&role));
            match role {
                Role::Keyboard(map) => {
                    device.lights = map.has_lights().then(|| map.clone());
                    device.keyboard = Some(KeyboardState::new(Keys::Described(KeyReader::new(map)), device.lights.is_some()));
                }
                Role::Mouse(map) | Role::Tablet(map) => device.pointing.push(Pointing::Described(PointerReader::new(map))),
                Role::TouchScreen(map) => device.pointing.push(Pointing::Touch(Box::new(TouchReader::new(map)))),
                Role::Controls(map) => device.media_keys = Some(MediaKeys::new(ControlReader::new(map))),
                Role::Touchpad(map) => pad = Some(map),
            }
        }
        (device, pad)
    }

    /// The touchpad was told to say where the fingers are, and has said these things about itself.
    /// Its mouse is listened to all the same: some pads have a stick beside them that is one.
    pub fn use_touchpad(&mut self, map: ContactMap, facts: &PadFacts) {
        self.parts.retain(|&(part, _)| part != Part::Mouse);
        self.parts.push((Part::Touchpad, facts.abilities(&map)));
        self.touchpad = Some(Pad::new(map, facts));
    }

    /// Whether nothing is known that it could be used as.
    pub fn is_unknown(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn moves_the_pointer(&self) -> bool {
        !self.pointing.is_empty() || self.touchpad.is_some()
    }

    /// The drivers for what it is used as, as the log calls them, and what it can do as that.
    pub fn drivers(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.parts.iter().map(|(part, how)| (driver_on_i2c(*part), how.as_str()))
    }

    /// Takes a report and puts what has happened into the input queue.
    pub fn report(&mut self, report: &[u8]) {
        self.pointing.iter_mut().filter_map(|pointing| pointing.report(report)).for_each(input::push);
        self.touchpad.iter_mut().for_each(|pad| pad.report(report));
        self.media_keys.iter_mut().for_each(|keys| keys.report(report));
        self.keyboard.iter_mut().for_each(|keyboard| keyboard.report(report));
    }

    /// Time has passed: presses the keys again that are held down long enough, and ends a click.
    pub fn tick(&mut self, now: u64) {
        self.touchpad.iter_mut().for_each(|pad| pad.tick(now));
        self.keyboard.iter_mut().for_each(|keyboard| keyboard.repeat(now));
        self.media_keys.iter_mut().for_each(|keys| keys.repeat(now));
    }

    /// Whether something is due soon, for which [`Self::tick`] has to be called every hundredth of a
    /// second.
    pub fn waits(&self) -> bool {
        self.touchpad.as_ref().is_some_and(Pad::waits)
            || self.keyboard.as_ref().is_some_and(|keyboard| keyboard.typematic.is_held())
            || self.media_keys.as_ref().is_some_and(|keys| keys.typematic.is_held())
    }

    /// The report that sets the lights of the lock keys, if they have to change. That was the last
    /// word about them until they change again, whatever becomes of the report.
    pub fn lights_to_send(&mut self) -> Option<LightReport> {
        let keyboard = self.keyboard.as_mut()?;
        let lights = keyboard.lights_to_show()?;
        keyboard.lights = Some(lights);
        self.lights.as_ref()?.light_report(layout::led_report(lights))
    }

    /// Lets go of everything that is held down, for a device that is not heard from any more.
    pub fn release_all(&mut self) {
        self.keyboard.iter_mut().for_each(KeyboardState::release_all);
        self.pointing.iter_mut().filter_map(Pointing::release_all).for_each(input::push);
        self.touchpad.iter_mut().for_each(Pad::release_all);
        self.media_keys.iter_mut().for_each(|keys| keys.typematic.stop());
    }
}
