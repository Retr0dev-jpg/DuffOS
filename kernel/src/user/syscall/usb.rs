//! Calls 288 to 303: devices on the USB, which are looked after in [`crate::user::usb`], and
//! Bluetooth, in [`crate::user::bluetooth`].

use duffos_abi::{Error, call};

use super::Outcome;
use crate::user::access::unused;
use crate::user::{Process, bluetooth, usb};

pub(super) fn call(process: &Process, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::USB_LIST => unused(&a[2..]).and_then(|()| usb::list(process, a[0], a[1])),
        call::USB_OPEN => unused(&a[2..]).and_then(|()| usb::open(process, a[0], a[1])),
        call::USB_CLOSE => unused(&a[1..]).and_then(|()| usb::close(process, a[0])),
        call::USB_DESCRIPTORS => unused(&a[3..]).and_then(|()| usb::descriptors(process, a[0], a[1], a[2])),
        call::USB_SETTING => unused(&a[2..]).and_then(|()| usb::setting(process, a[0], a[1])),
        call::USB_CONTROL => unused(&a[5..]).and_then(|()| usb::control(process, a)),
        call::USB_TRANSFER => unused(&a[5..]).and_then(|()| usb::transfer(process, a)),
        call::USB_STREAM => unused(&a[5..]).and_then(|()| usb::stream(process, a)),
        call::BLUETOOTH_INFO => unused(&a[1..]).and_then(|()| bluetooth::info(process, a[0])),
        call::BLUETOOTH_LIST => unused(&a[2..]).and_then(|()| bluetooth::list(process, a[0], a[1])),
        call::BLUETOOTH_CONTROL => unused(&a[2..]).and_then(|()| bluetooth::control(process, a[0], a[1])),
        _ => Err(Error::BadCall),
    };
    result.into()
}
