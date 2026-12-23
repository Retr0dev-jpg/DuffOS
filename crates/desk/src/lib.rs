//! What the DuffOS desktop is made of.
//!
//! * [`shortcut`]: a shortcut is a small file of text that stands for a
//!   program, a file or a folder; this reads and writes it.
//! * [`grid`]: the cells the icons of the desktop stand in, and which icon
//!   the arrow keys go to.
//! * [`places`]: which icon stands in which cell, as the registry keeps
//!   it, also on a screen that has fewer cells than the one the places
//!   were chosen on.
//! * [`standard`]: the icons a new desktop has, and putting back the
//!   ones that are gone.
//! * [`bin`]: the Recycle Bin, where what was deleted waits: put in,
//!   listed, brought back, removed for good, and tidied after a cut.
//! * [`notices`]: what the system and the programs tell the user: what is on
//!   the screen, for how long, and what is kept in a list.
//!
//! Nothing here knows about pixels beyond the size of a cell or about
//! windows, and the bin reaches the volume through the trait the explorer
//! has for it, so all of it is tested on the build machine; the Desktop,
//! the File Explorer and the tool that builds the system add the rest.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod bin;
pub mod grid;
pub mod notices;
pub mod places;
pub mod shortcut;
pub mod standard;

#[cfg(test)]
mod testing;
