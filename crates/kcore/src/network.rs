//! What the PCI bus says about the network adapters of a computer, before
//! any driver has looked at one: which devices they are, and which of them
//! are for Wi-Fi.

/// The class of network controllers, whatever they are connected with.
pub const CLASS_NETWORK: u8 = 0x02;
/// The subclass of network controllers that are none of the kinds the
/// classes of PCI have a number for: Ethernet, token ring and others of
/// their time. Wi-Fi came too late to get one, so its adapters are here,
/// and in a PC nothing else is. (A few adapters for the networks between
/// servers are, too; they are taken for Wi-Fi.)
const SUBCLASS_OTHER: u8 = 0x80;

/// Whether a device of this class is an adapter for Wi-Fi.
pub fn is_wifi(class: u8, subclass: u8) -> bool {
    (class, subclass) == (CLASS_NETWORK, SUBCLASS_OTHER)
}

/// Who makes an adapter for Wi-Fi, by the vendor it names on the bus.
/// `None` for a vendor that is not known for them.
pub fn wifi_maker(vendor_id: u16) -> Option<&'static str> {
    Some(match vendor_id {
        0x8086 => "Intel",
        0x10EC => "Realtek",
        0x14C3 => "MediaTek",
        0x1814 => "Ralink",
        0x168C => "Qualcomm Atheros",
        0x17CB => "Qualcomm",
        0x14E4 => "Broadcom",
        0x11AB | 0x1B4B => "Marvell",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adapter_for_wifi_is_told_from_one_with_a_cable() {
        assert!(is_wifi(0x02, 0x80));
        // An Ethernet adapter, and a device of another kind with the same
        // subclass (a bridge).
        assert!(!is_wifi(0x02, 0x00));
        assert!(!is_wifi(0x06, 0x80));
    }

    #[test]
    fn the_makers_of_wifi_adapters() {
        assert_eq!(wifi_maker(0x8086), Some("Intel"));
        assert_eq!(wifi_maker(0x14C3), Some("MediaTek"));
        // Red Hat makes the devices of QEMU, and none of them is one.
        assert_eq!(wifi_maker(0x1B36), None);
    }
}
