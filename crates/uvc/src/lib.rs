//! Cameras on the USB: the video class, versions 1.0 to 1.5.
//!
//! A camera has an interface that its pictures come over. Behind that stands in which
//! forms it can send them, how large, and how many in a second; [`read`] makes a [`Camera`]
//! of it with a [`Mode`] for each. The computer proposes one, the camera says what it makes
//! of that, and the computer agrees to it: that is [`agree`]. From then on the pictures come in
//! packets, each with a few bytes in front that say to which picture it belongs. The
//! [`Assembler`] puts them together again, and [`draw`] makes pixels of them.
//!
//! Who carries the requests is a [`Wire`], so that all of this can be tried without a camera.
//!
//! **A camera is a stranger.** What it says about itself can be wrong or made to do harm.
//! Its descriptors are only read as far as they go. How many bytes a picture has is worked out
//! from its size and not believed, and no picture is larger than [`MOST_PIXELS`]. A picture of
//! which something is missing is not shown: what comes behind the gap would be in the wrong
//! place.
//!
//! What is not done: H.264 and the other forms that need the picture before to draw this
//! one, and telling the camera to be brighter or sharper. It looks after that itself unless it
//! is told otherwise. Colours are taken for those of the usual television (BT.601), which is what
//! a camera means that says nothing about it.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod agree;
mod assemble;
mod describe;
mod draw;

pub use agree::{Agreed, Refusal, Way, Wire, agree};
pub use assemble::{Assembler, Pieces};
pub use describe::{Bulk, Camera, Form, Intervals, Mode, Setting, per_second, read};
pub use draw::draw;

/// So many pixels across and down.
pub type Size = (u32, u32);

/// The longest side of a picture, and the most pixels it has: more than any camera for a
/// desk makes of a film. Such a picture takes some 50 MB as pixels.
pub const MOST_SIDE: u32 = 8192;
pub const MOST_PIXELS: u32 = 4096 * 3072;
