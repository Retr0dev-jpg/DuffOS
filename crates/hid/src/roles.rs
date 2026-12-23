//! What a device is, made out from the fields of its reports.

use alloc::vec::Vec;

use crate::contacts::ContactMap;
use crate::controls::ControlMap;
use crate::descriptor::Descriptor;
use crate::keys::KeyMap;
use crate::pointer::PointerMap;
use crate::usage::Usage;

/// Something a device can be used as, and where to look for it in the reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    Keyboard(KeyMap),
    Mouse(PointerMap),
    Tablet(PointerMap),
    TouchScreen(ContactMap),
    /// Most touchpads are a mouse as well, until they are told not to be.
    Touchpad(ContactMap),
    /// Keys for the volume and the like.
    Controls(ControlMap),
}

/// Everything a device can be used as; empty if nothing is known about it, such
/// as a gamepad. A device can have several roles but each only once, in the
/// order in which they stand in [`Role`].
pub fn roles(descriptor: &Descriptor) -> Vec<Role> {
    let [mouse, tablet] = PointerMap::find(descriptor);
    [
        KeyMap::find(descriptor).map(Role::Keyboard),
        mouse.map(Role::Mouse),
        tablet.map(Role::Tablet),
        ContactMap::find(descriptor, Usage::TOUCH_SCREEN).map(Role::TouchScreen),
        ContactMap::find(descriptor, Usage::TOUCHPAD).map(Role::Touchpad),
        ControlMap::find(descriptor).map(Role::Controls),
    ]
    .into_iter()
    .flatten()
    .collect()
}
