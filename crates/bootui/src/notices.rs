//! What a person has to know who looks at the choices of a start. It stands above the
//! keys, in one line.
//!
//! `{version}` is a version of DuffOS, and `{why}` a word of the firmware.

use duffos_lang::t;

/// It is said only if they are two at least.
pub const UNFINISHED: &str = t!("The last {count} starts did not get to the desktop.");
/// The boot record is missing or damaged.
pub const NO_RECORD: &str = t!("Nobody knows which version is used here. The one you start will be.");
pub const CANNOT_START: &str = t!("DuffOS {version}, the version that is used, cannot be started.");
/// Secure Boot is on, and the firmware does not know who has signed the kernel.
pub const NOT_SIGNED: &str = t!("The firmware does not know the signature of DuffOS {version}.");
pub const REFUSED: &str = t!("The firmware does not start DuffOS {version} ({why}).");
pub const CAME_BACK: &str = t!("DuffOS {version} has ended by itself.");
pub const NOT_TRIED: &str = t!("DuffOS {version} is not tried: the disk cannot be written.");
pub const NO_VERSION: &str = t!("There is no DuffOS on this disk that can be started.");
/// The settings of the computer were chosen.
pub const NO_SETTINGS: &str = t!("The firmware does not take the wish to show its settings.");
/// Another system was chosen.
pub const NO_OTHER: &str = t!("The firmware does not take the wish to start another system.");
