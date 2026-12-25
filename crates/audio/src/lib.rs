//! Sound, without the hardware that makes it heard.
//!
//! Inside the system a sound has one form: 48,000 times a second a number for
//! the left and one for the right ear, 16 bits each ([`Frame`], [`RATE`]).
//! Everything else is brought into this form once, where it comes in, or out
//! of it, where a device wants something else:
//!
//! * [`mix`] adds up what several programs play, each as loud as it should be.
//! * [`level`] turns a volume of 0 to 100 percent into a factor.
//! * [`resample`] makes 48,000 frames a second out of 44,100, and the like.
//! * [`convert`] reads and writes other kinds of numbers and of channels.
//! * [`tone`] makes the sounds of the system out of notes.
//! * [`stream`] is what lies between a program that plays and the mixer, and
//!   decides what is heard when the program is late.
//! * [`mixer`] takes 10 ms of every stream and makes 10 ms for the device.
//! * [`device`] is what the devices are called.
//!
//! And there is what a driver for Intel HD Audio has to know, which is what
//! makes the sound in most computers:
//!
//! * [`hda`] has the registers of the controller, and the words it and the
//!   codecs behind it are spoken to with.
//! * [`codec`] finds the way of a sound through a codec, to the loudspeaker or
//!   from the microphone.
//! * [`lap`] counts how much of its buffer a device has played, and sees when what
//!   it says cannot be true.
//!
//! For headsets and loudspeakers on a USB cable it is:
//!
//! * [`uac`] reads what such a device says about itself, and knows what to tell it.
//! * [`pace`] cuts the sound into packets, as many frames in each as the device plays
//!   meanwhile.
//!
//! The mixer runs in the kernel, which does not touch the registers for
//! floating point. So all of this is made with integers, for the programs as
//! well. A factor is a number of 32768ths ([`mix::Gain`]). What has to be
//! computed with a sine or a logarithm is in tables; the tests make the same
//! tables with floating point and compare them.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod codec;
pub mod convert;
pub mod device;
pub mod hda;
pub mod lap;
pub mod level;
pub mod mix;
pub mod mixer;
pub mod pace;
pub mod resample;
pub mod stream;
pub mod tone;
pub mod uac;

/// What is heard at one moment: left and right.
pub type Frame = [i16; 2];

/// How many frames the system plays in a second.
pub const RATE: u32 = 48_000;

/// Nothing to be heard.
pub const SILENCE: Frame = [0, 0];

/// A number that became larger than a sample can be stays at the end of the
/// range. Were its upper bits cut off, a loud moment would become a crack.
pub(crate) fn saturated(value: i64) -> i16 {
    value.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}
