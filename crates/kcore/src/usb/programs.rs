//! What a program may do with a USB device.
//!
//! A program gets one interface of a device, and the others may be in the hands of
//! the system or of another program. So a request over the control endpoint, which
//! belongs to all of them, is looked at before it is sent: it has to be about the
//! interface of the program or one of its endpoints.

use super::{
    ClassCode, REQUEST_CLEAR_FEATURE, REQUEST_GET_DESCRIPTOR, REQUEST_SET_INTERFACE, RECIPIENT_ENDPOINT,
    RECIPIENT_INTERFACE, Setup, class,
};

/// `request_type`: where a request of the USB specification itself has zeros, one of a
/// class or of the maker of the device has something.
const TYPE_MASK: u8 = 0x60;
/// `request_type`: who is meant.
const RECIPIENT_MASK: u8 = 0x1F;
const REQUEST_SET_FEATURE: u8 = 3;
/// Printers: asks what the printer is called and which languages it knows.
const PRINTER_GET_DEVICE_ID: (u8, u8) = (0xA1, 0);
/// Printers: forget what you have got. This is how those of the time of USB 1.0 want it
/// asked: of "something else" than an interface, with its number nevertheless.
const PRINTER_OLD_SOFT_RESET: (u8, u8) = (0x23, 2);

/// Among [`class::MISCELLANEOUS`]: network adapters that speak RNDIS, as telephones do.
const RNDIS: u8 = 4;

/// Whether an interface with this code is for programs, if no driver of the system
/// has taken it. What the system looks after itself is not: keyboards and all else that
/// is an input device, disks, hubs, network adapters, sound, Bluetooth. That goes also for
/// one of these that DuffOS has no driver for.
pub fn is_for_programs(code: &ClassCode) -> bool {
    match code.class {
        class::AUDIO
        | class::COMMUNICATION
        | class::COMMUNICATION_DATA
        | class::HID
        | class::MASS_STORAGE
        | class::HUB
        | class::WIRELESS => false,
        class::MISCELLANEOUS => code.subclass != RNDIS,
        _ => true,
    }
}

/// Whether a program may send this request, which has the interface `number` with the
/// code `code` and, in the setting it is in, the endpoints with these addresses.
///
/// It can read any descriptor of the device. What puts an interface into another setting,
/// or ends the halt of an endpoint, changes something that the controller has to know of
/// as well: for that there are calls of their own.
pub fn may_send(setup: &Setup, code: &ClassCode, number: u8, endpoints: impl IntoIterator<Item = u8>) -> bool {
    let [low, high] = setup.index.to_le_bytes();
    let of_printers = |known| code.class == class::PRINTER && (setup.request_type, setup.request) == known;
    let is_standard = setup.request_type & TYPE_MASK == 0;
    match setup.request_type & RECIPIENT_MASK {
        0 => is_standard && setup.is_in() && setup.request == REQUEST_GET_DESCRIPTOR,
        RECIPIENT_INTERFACE => {
            let is_its_own = if of_printers(PRINTER_GET_DEVICE_ID) {
                // This one request has the interface in the other half.
                high == number
            } else {
                low == number
            };
            is_its_own && !(is_standard && setup.request == REQUEST_SET_INTERFACE)
        }
        RECIPIENT_ENDPOINT => {
            let changes = is_standard && matches!(setup.request, REQUEST_CLEAR_FEATURE | REQUEST_SET_FEATURE);
            !changes && high == 0 && endpoints.into_iter().any(|address| address == low)
        }
        _ => of_printers(PRINTER_OLD_SOFT_RESET) && setup.index == number.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::LANGUAGE_ENGLISH_US;
    use super::*;

    const fn code(class: u8) -> ClassCode {
        ClassCode { class, subclass: 1, protocol: 2 }
    }

    #[test]
    fn what_the_system_looks_after_is_not_for_programs() {
        for class in [0x01, 0x02, 0x03, 0x08, 0x09, 0x0A, 0xE0] {
            assert!(!is_for_programs(&code(class)), "{class:#x}");
        }
        for class in [0x00, 0x06, 0x07, 0x0B, 0x0E, 0x77, 0xFF] {
            assert!(is_for_programs(&code(class)), "{class:#x}");
        }
        // A telephone that lends its network, and a device that measures.
        assert!(!is_for_programs(&ClassCode { class: 0xEF, subclass: 4, protocol: 1 }));
        assert!(is_for_programs(&ClassCode { class: 0xEF, subclass: 5, protocol: 0 }));
    }

    fn may(request_type: u8, request: u8, value: u16, index: u16) -> bool {
        let setup = Setup { request_type, request, value, index, length: 8 };
        may_send(&setup, &code(0xFF), 2, [0x01, 0x82])
    }

    #[test]
    fn a_request_is_about_the_interface_of_the_program() {
        // Of its class and of its maker, to it and from it, and those of USB itself.
        assert!(may(0x21, 9, 0, 2) && may(0xA1, 1, 0, 2) && may(0x41, 7, 5, 2) && may(0xC1, 7, 5, 2));
        assert!(may(0x81, 0, 0, 2) && may(0x81, 6, 0x2200, 2));
        // Something inside of the interface can be named in the upper half.
        assert!(may(0xA1, 0x81, 0x0100, 0x0302));
        // About its endpoints.
        assert!(may(0x22, 1, 0, 0x82) && may(0x82, 0, 0, 0x01));
        // About others, about the device, about nobody that there is.
        assert!(!may(0x21, 9, 0, 1) && !may(0x21, 9, 0, 0x0201) && !may(0x81, 0, 0, 3));
        assert!(!may(0x22, 1, 0, 0x81) && !may(0x22, 1, 0, 0x0182) && !may(0x22, 1, 0, 0));
        assert!(!may(0x40, 7, 5, 2) && !may(0xC0, 7, 5, 2) && !may(0x23, 3, 4, 2) && !may(0x24, 3, 4, 2));
    }

    #[test]
    fn descriptors_are_for_everybody_and_settings_are_not() {
        assert!(may(0x80, 6, 0x0100, 0) && may(0x80, 6, 0x0302, LANGUAGE_ENGLISH_US));
        // Writing one, the address, the configuration, how the device is.
        assert!(!may(0x00, 7, 0x0100, 0) && !may(0x00, 5, 1, 0) && !may(0x00, 9, 1, 0) && !may(0x80, 0, 0, 0));
        // The same number as a request of the maker.
        assert!(!may(0xC0, 6, 0x0100, 0));
        // Another setting, and the halt of an endpoint, which is the business of the system. A
        // request of a class can have the same number.
        assert!(!may(0x01, 11, 1, 2) && may(0x21, 11, 1, 2));
        assert!(!may(0x02, 1, 0, 0x82) && !may(0x02, 3, 0, 0x82) && may(0x22, 3, 0, 0x82));
    }

    #[test]
    fn a_printer_is_asked_what_it_is_called() {
        let ask = |class, index| {
            let setup = Setup { request_type: 0xA1, request: 0, value: 0, index, length: 1024 };
            may_send(&setup, &code(class), 2, [])
        };
        assert!(ask(0x07, 0x0200) && ask(0x07, 0x0201));
        assert!(!ask(0x07, 0x0002) && !ask(0x07, 0x0100) && !ask(0xFF, 0x0200));
        assert!(ask(0xFF, 0x0002));
        // How it is is asked as usual.
        let status = Setup { request_type: 0xA1, request: 1, value: 0, index: 2, length: 1 };
        assert!(may_send(&status, &code(0x07), 2, []));
    }

    #[test]
    fn a_printer_can_be_told_to_forget_in_the_old_way() {
        let forget = |class, request, index| {
            let setup = Setup { request_type: 0x23, request, value: 0, index, length: 0 };
            may_send(&setup, &code(class), 2, [])
        };
        assert!(forget(0x07, 2, 2));
        // The same is a request about a port for a hub, and nothing else is let through.
        assert!(!forget(0xFF, 2, 2) && !forget(0x07, 3, 2) && !forget(0x07, 2, 1) && !forget(0x07, 2, 0x0102));
    }
}
