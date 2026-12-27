//! What the PCI bus says about the network adapters of a computer, before
//! any driver has looked at one: which devices they are, which of them
//! are for Wi-Fi, and what some are that DuffOS has no driver for.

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

/// What an adapter with a socket for a cable is, if it is one of those that many PCs have and that
/// DuffOS has no driver for. Whoever has one is told by its name that it is this one and not a fault. Each
/// of them is started and used in another way than those that are driven, also where the same
/// firm has made it or it is sold under the same name.
pub fn without_driver(vendor_id: u16, device_id: u16) -> Option<&'static str> {
    Some(match (vendor_id, device_id) {
        // From before PCI Express, with descriptors like those of the 8168 and another way to its cable.
        (0x10EC, 0x8169) => "Realtek RTL8169 Gigabit Ethernet",
        (0x10EC, 0x8167) => "Realtek RTL8169SC Gigabit Ethernet",
        (0x10EC, 0x8126) => "Realtek RTL8126 5 Gigabit Ethernet",
        (0x10EC, 0x5000) => "Realtek Killer E5000 5 Gigabit Ethernet",
        (0x10EC, 0x8127) => "Realtek RTL8127 10 Gigabit Ethernet",
        // Attansic was the first to make these, then Atheros, then Qualcomm.
        (0x1969, 0x1048) => "Attansic L1 Gigabit Ethernet",
        (0x1969, 0x2048) => "Attansic L2 Fast Ethernet",
        (0x1969, 0x1026) => "Atheros AR8121 Ethernet",
        (0x1969, 0x1062 | 0x1063 | 0x1066 | 0x1067) => "Atheros AR813x Ethernet",
        (0x1969, 0x1073 | 0x1083 | 0x2060 | 0x2062) => "Atheros AR815x Ethernet",
        (0x1969, 0x1090 | 0x1091) => "Qualcomm Atheros AR816x Ethernet",
        (0x1969, 0x10A0 | 0x10A1) => "Qualcomm Atheros QCA817x Ethernet",
        (0x1969, 0xE091) => "Qualcomm Killer E2200 Gigabit Ethernet",
        (0x1969, 0xE0A1) => "Qualcomm Killer E2400 Gigabit Ethernet",
        (0x1969, 0xE0B1) => "Qualcomm Killer E2500 Gigabit Ethernet",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realtek;

    #[test]
    fn an_adapter_for_wifi_is_told_from_one_with_a_cable() {
        assert!(is_wifi(0x02, 0x80));
        // An Ethernet adapter, and a device of another kind with the same
        // subclass (a bridge).
        assert!(!is_wifi(0x02, 0x00));
        assert!(!is_wifi(0x06, 0x80));
    }

    #[test]
    fn adapters_without_a_driver_have_a_name() {
        assert_eq!(without_driver(0x1969, 0xE0B1), Some("Qualcomm Killer E2500 Gigabit Ethernet"));
        // The other one of nearly the same name is Realtek's, and is driven.
        assert_eq!(without_driver(0x10EC, 0x2502), None);
        // One of QEMU's.
        assert_eq!(without_driver(0x1AF4, 0x1000), None);
        for vendor_id in [0x10EC, 0x1969] {
            for device_id in 0..=u16::MAX {
                let Some(name) = without_driver(vendor_id, device_id) else {
                    continue;
                };
                assert_eq!(realtek::model(vendor_id, device_id, 0xFF), None, "{vendor_id:04x}:{device_id:04x}");
                // So much fits in the state of the network.
                assert!(name.len() <= 48, "{name}");
            }
        }
    }

    #[test]
    fn the_makers_of_wifi_adapters() {
        assert_eq!(wifi_maker(0x8086), Some("Intel"));
        assert_eq!(wifi_maker(0x14C3), Some("MediaTek"));
        // Red Hat makes the devices of QEMU, and none of them is one.
        assert_eq!(wifi_maker(0x1B36), None);
    }
}
