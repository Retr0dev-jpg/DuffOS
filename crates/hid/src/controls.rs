//! Keys that type nothing and do something: louder, darker, the next piece of
//! music. They are on keyboards, on headsets, and on some mice.

use alloc::vec;
use alloc::vec::Vec;

use crate::descriptor::{Descriptor, Field, FieldKind};
use crate::place::is_report;
use crate::usage::{Usage, page};

/// What such a key asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    VolumeUp,
    VolumeDown,
    Mute,
    PlayPause,
    Next,
    Previous,
    Stop,
    BrightnessUp,
    BrightnessDown,
    Sleep,
    Power,
}

impl Control {
    /// What a key asks for that is among the letters of a keyboard, by its usage there. The
    /// usages 0x7F to 0x81 are what keyboards have for the volume that say nothing about a
    /// part of their own for such keys; those from 0xE8 on are used by some for the rest, and
    /// are the numbers that the keys of a PS/2 keyboard get.
    pub fn of_key(usage: u8) -> Option<Self> {
        Some(match usage {
            0x7F => Self::Mute,
            0x80 => Self::VolumeUp,
            0x81 => Self::VolumeDown,
            0xE8 => Self::PlayPause,
            0xE9 => Self::Stop,
            0xEA => Self::Previous,
            0xEB => Self::Next,
            _ => return None,
        })
    }

    /// Whether holding the key down does it again and again.
    pub fn repeats(self) -> bool {
        matches!(self, Self::VolumeUp | Self::VolumeDown | Self::BrightnessUp | Self::BrightnessDown)
    }
}

/// The usages that are known, and what they ask for. The switches for the whole
/// computer are in two pages: older keyboards have them in the first.
const KNOWN: [(Usage, Control); 15] = [
    (Usage::new(page::DESKTOP, 0x81), Control::Power),
    (Usage::new(page::DESKTOP, 0x82), Control::Sleep),
    (Usage::new(page::CONSUMER, 0x30), Control::Power),
    (Usage::new(page::CONSUMER, 0x32), Control::Sleep),
    (Usage::new(page::CONSUMER, 0x6F), Control::BrightnessUp),
    (Usage::new(page::CONSUMER, 0x70), Control::BrightnessDown),
    // Some remote controls and headsets have a key for each of the two.
    (Usage::new(page::CONSUMER, 0xB0), Control::PlayPause),
    (Usage::new(page::CONSUMER, 0xB1), Control::PlayPause),
    (Usage::new(page::CONSUMER, 0xB5), Control::Next),
    (Usage::new(page::CONSUMER, 0xB6), Control::Previous),
    (Usage::new(page::CONSUMER, 0xB7), Control::Stop),
    (Usage::new(page::CONSUMER, 0xCD), Control::PlayPause),
    (Usage::new(page::CONSUMER, 0xE2), Control::Mute),
    (Usage::new(page::CONSUMER, 0xE9), Control::VolumeUp),
    (Usage::new(page::CONSUMER, 0xEA), Control::VolumeDown),
];

/// Where the keys are in the reports of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlMap {
    fields: Vec<Field>,
}

impl ControlMap {
    /// Looks for such keys, in whatever part of the device they are.
    pub(crate) fn find(descriptor: &Descriptor) -> Option<Self> {
        let is_known = |field: &&Field| KNOWN.iter().any(|&(usage, _)| field.usages.position(usage).is_some());
        let fields: Vec<Field> =
            descriptor.fields_of(FieldKind::Input).filter(|field| field.is_input()).filter(is_known).cloned().collect();
        (!fields.is_empty()).then_some(Self { fields })
    }
}

/// Reads the reports with such keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlReader {
    map: ControlMap,
    /// The keys that are down, for each field of the map: a bit for each entry
    /// of [`KNOWN`].
    down: Vec<u16>,
}

impl ControlReader {
    pub fn new(map: ControlMap) -> Self {
        let down = vec![0; map.fields.len()];
        Self { map, down }
    }

    /// The key that is held down and asks for something again and again, if there is one.
    pub fn held(&self) -> Option<Control> {
        let down = self.down.iter().fold(0, |all, down| all | down);
        let is_down = |(index, _): &(usize, &(Usage, Control))| down & 1 << index != 0;
        KNOWN.iter().enumerate().filter(is_down).map(|(_, &(_, control))| control).find(|control| control.repeats())
    }

    /// Takes a report and says which keys went down with it. A key that is held
    /// down is said once.
    pub fn report(&mut self, bytes: &[u8], out: &mut dyn FnMut(Control)) {
        for (field, down) in self.map.fields.iter().zip(&mut self.down) {
            if !is_report(bytes, field.report, field.needs()) {
                continue;
            }
            let mut now = 0;
            field.each_on(bytes, &mut |usage| {
                if let Some(index) = KNOWN.iter().position(|&(known, _)| known == usage) {
                    now |= 1 << index;
                }
            });
            for (index, (_, control)) in KNOWN.iter().enumerate() {
                if now & !*down & 1 << index != 0 {
                    out(*control);
                }
            }
            *down = now;
        }
    }
}
