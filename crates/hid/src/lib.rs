//! What keyboards, mice, tablets, touch screens and touchpads report, and how
//! they say what their reports mean.
//!
//! Such a device is a "human interface device". It sends short reports, and
//! which bit of a report is which key is up to its maker. So that a system
//! can read them all the same, the device describes its reports in a small
//! language of its own, the report descriptor (Device Class Definition for HID
//! 1.11, section 6.2.2; what the numbers in it stand for is in the HID Usage
//! Tables). It is the same whether the device hangs on USB, on the I2C bus of
//! a laptop or on Bluetooth: this crate knows nothing of how the bytes came.
//!
//! * [`parse`] reads a report descriptor: which fields there are, and where.
//! * [`roles`] finds out what the fields make: a keyboard, a mouse, a tablet, a
//!   touch screen, a touchpad, keys for the volume and the like. One device can
//!   be several of them, such as the receiver of a wireless keyboard and mouse.
//! * [`KeyReader`], [`PointerReader`], [`TouchReader`] and [`ControlReader`] read
//!   the reports, each for one role. They remember what was held down, because
//!   a report says how things are and not what has changed.
//! * A touchpad has to be told that it is to be one ([`set_up`]), its reports say no
//!   more than where the fingers are ([`FrameReader`]), and what that means is found out
//!   by [`Touchpad`].
//!
//! Whoever builds a device decides what is in its descriptor and in its
//! reports, and so does whoever wants to break into a computer with one. The
//! descriptor has limits in every direction ([`MAX_BYTES`] and its neighbours),
//! nothing is read outside of a report, and the readers take no memory while
//! they read, so they can work in an interrupt.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod contacts;
mod controls;
mod descriptor;
mod frames;
mod keys;
mod place;
mod pointer;
mod promise;
mod roles;
#[cfg(any(test, feature = "samples"))]
pub mod samples;
mod setup;
#[cfg(test)]
mod standard;
#[cfg(test)]
mod tests;
mod touchpad;
mod usage;

pub use contacts::{ContactMap, ContactPlaces, PadSettings, TouchReader};
pub use controls::{Control, ControlMap, ControlReader};
pub use descriptor::{
    Collection, CollectionKind, Descriptor, DescriptorError, Fault, Field, FieldKind, Flags, MAX_BYTES, MAX_DEPTH, MAX_FIELDS,
    MAX_REPORT_BYTES, Report, Unit, parse,
};
pub use frames::{Contact, Frame, FrameReader, MOST_FINGERS};
pub use keys::{KeyChange, KeyMap, KeyReader, LightReport};
pub use place::Place;
pub use pointer::{Motion, PointerChange, PointerMap, PointerReader};
pub use promise::Promise;
pub use roles::{Role, roles};
pub use setup::{Features, PadFacts, PadKind, is_set_up, set_up, set_up_screen};
pub use touchpad::{Action, Preferences, Touchpad, button};
pub use usage::{Usage, Usages};
