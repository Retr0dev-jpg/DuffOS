//! PCI configuration space: register layout, class names and BAR decoding.

/// Offsets of the configuration registers DuffOS uses.
pub mod reg {
    pub const VENDOR_ID: u8 = 0x00;
    pub const DEVICE_ID: u8 = 0x02;
    pub const COMMAND: u8 = 0x04;
    pub const REVISION: u8 = 0x08;
    pub const PROG_IF: u8 = 0x09;
    pub const SUBCLASS: u8 = 0x0A;
    pub const CLASS: u8 = 0x0B;
    pub const HEADER_TYPE: u8 = 0x0E;
    pub const BAR0: u8 = 0x10;
    /// Only in the header of a PCI-to-PCI bridge.
    pub const SECONDARY_BUS: u8 = 0x19;
    pub const INTERRUPT_LINE: u8 = 0x3C;
    pub const INTERRUPT_PIN: u8 = 0x3D;
}

/// Command register: respond to I/O port access.
pub const COMMAND_IO: u16 = 1 << 0;
/// Command register: respond to memory access.
pub const COMMAND_MEMORY: u16 = 1 << 1;
/// Command register: the device may start transfers itself (needed for DMA).
pub const COMMAND_BUS_MASTER: u16 = 1 << 2;
/// Command register: do not assert the legacy interrupt line.
pub const COMMAND_INTERRUPT_DISABLE: u16 = 1 << 10;

/// Header type bit: the device has more than one function.
pub const HEADER_MULTIFUNCTION: u8 = 0x80;
/// Header layout of a PCI-to-PCI bridge (after masking the bit above).
pub const HEADER_BRIDGE: u8 = 0x01;

/// Class code of mass storage controllers.
pub const CLASS_STORAGE: u8 = 0x01;
/// Subclass of Serial ATA controllers.
pub const SUBCLASS_SATA: u8 = 0x06;
/// Programming interface of a SATA controller in AHCI mode.
pub const PROG_IF_AHCI: u8 = 0x01;
/// Class code of serial bus controllers.
pub const CLASS_SERIAL_BUS: u8 = 0x0C;
/// Subclass of USB host controllers.
pub const SUBCLASS_USB: u8 = 0x03;
/// Programming interface of a USB host controller of the xHCI kind.
pub const PROG_IF_XHCI: u8 = 0x30;
/// Programming interface of a USB device controller, which is none for
/// devices to be plugged into.
pub const PROG_IF_USB_DEVICE: u8 = 0xFE;

/// Describes what a device is, from its class code.
pub fn class_name(class: u8, subclass: u8, prog_if: u8) -> &'static str {
    match (class, subclass, prog_if) {
        (0x00, _, _) => "Device without a class",
        (0x01, 0x00, _) => "SCSI controller",
        (0x01, 0x01, _) => "IDE controller",
        (0x01, 0x04, _) => "RAID controller",
        (0x01, 0x06, 0x01) => "SATA controller (AHCI)",
        (0x01, 0x06, _) => "SATA controller",
        (0x01, 0x07, _) => "SAS controller",
        (0x01, 0x08, 0x02) => "NVMe controller",
        (0x01, 0x08, _) => "Non-volatile memory controller",
        (0x01, _, _) => "Mass storage controller",
        (0x02, 0x00, _) => "Ethernet controller",
        (0x02, _, _) => "Network controller",
        (0x03, 0x00, _) => "VGA-compatible display controller",
        (0x03, _, _) => "Display controller",
        (0x04, 0x01, _) | (0x04, 0x03, _) => "Audio device",
        (0x04, _, _) => "Multimedia controller",
        (0x05, _, _) => "Memory controller",
        (0x06, 0x00, _) => "Host bridge",
        (0x06, 0x01, _) => "ISA bridge",
        (0x06, 0x04, _) => "PCI-to-PCI bridge",
        (0x06, 0x80, _) => "System bridge",
        (0x06, _, _) => "Bridge",
        (0x07, 0x00, _) => "Serial port controller",
        (0x07, _, _) => "Communication controller",
        (0x08, _, _) => "System peripheral",
        (0x09, _, _) => "Input device controller",
        (0x0C, 0x03, 0x00) => "USB controller (UHCI)",
        (0x0C, 0x03, 0x10) => "USB controller (OHCI)",
        (0x0C, 0x03, 0x20) => "USB controller (EHCI)",
        (0x0C, 0x03, 0x30) => "USB controller (xHCI)",
        (0x0C, 0x03, _) => "USB controller",
        (0x0C, 0x05, _) => "SMBus controller",
        (0x0C, _, _) => "Serial bus controller",
        (0x0D, _, _) => "Wireless controller",
        (0x10, _, _) => "Encryption controller",
        (0x11, _, _) => "Signal processing controller",
        (0xFF, _, _) => "Vendor-specific device",
        _ => "Unknown device",
    }
}

/// A decoded base address register: where a device's registers are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Memory {
        address: u64,
        size: u64,
        prefetchable: bool,
        /// The register is 64 bits wide and occupies two BAR slots.
        wide: bool,
    },
    Io {
        port: u32,
        size: u32,
    },
}

/// Whether a BAR value belongs to a 64-bit memory BAR, whose upper half is
/// in the following BAR slot.
pub fn bar_is_wide(value: u32) -> bool {
    value & 0x1 == 0 && (value >> 1) & 0x3 == 0x2
}

/// Decodes a BAR.
///
/// `value` is what the register holds and `mask` what it reads back after
/// all ones were written to it. For a 64-bit BAR, `upper` holds the same
/// pair for the following slot. Returns `None` for a BAR that is not
/// implemented.
pub fn decode_bar(value: u32, mask: u32, upper: Option<(u32, u32)>) -> Option<Bar> {
    if value & 0x1 != 0 {
        let mask = mask & !0x3;
        if mask == 0 {
            return None;
        }
        // Devices may implement only the low 16 bits of an I/O BAR.
        let mask = if mask >> 16 == 0 { mask | 0xFFFF_0000 } else { mask };
        return Some(Bar::Io {
            port: value & !0x3,
            size: (!mask).wrapping_add(1),
        });
    }

    let wide = bar_is_wide(value);
    let (upper_value, upper_mask) = match (wide, upper) {
        (true, Some(pair)) => pair,
        (true, None) => return None,
        (false, _) => (0, u32::MAX),
    };
    let mask = (upper_mask as u64) << 32 | (mask & !0xF) as u64;
    if mask == 0 || mask == (u32::MAX as u64) << 32 {
        return None;
    }
    Some(Bar::Memory {
        address: (upper_value as u64) << 32 | (value & !0xF) as u64,
        size: (!mask).wrapping_add(1),
        prefetchable: value & 0x8 != 0,
        wide,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_devices_duffos_meets() {
        assert_eq!(class_name(0x01, 0x06, 0x01), "SATA controller (AHCI)");
        assert_eq!(class_name(0x01, 0x06, 0x00), "SATA controller");
        assert_eq!(class_name(0x01, 0x08, 0x02), "NVMe controller");
        assert_eq!(class_name(0x06, 0x00, 0x00), "Host bridge");
        assert_eq!(class_name(0x06, 0x04, 0x00), "PCI-to-PCI bridge");
        assert_eq!(class_name(0x03, 0x00, 0x00), "VGA-compatible display controller");
        assert_eq!(class_name(0x0C, 0x03, 0x30), "USB controller (xHCI)");
        assert_eq!(class_name(0x0C, 0x05, 0x00), "SMBus controller");
        assert_eq!(class_name(0x42, 0x00, 0x00), "Unknown device");
    }

    #[test]
    fn decodes_32_bit_memory_bars() {
        // 4 KiB of registers at 0xFEBF1000, as the AHCI controller of QEMU.
        assert_eq!(
            decode_bar(0xFEBF_1000, 0xFFFF_F000, None),
            Some(Bar::Memory {
                address: 0xFEBF_1000,
                size: 0x1000,
                prefetchable: false,
                wide: false
            })
        );
        // The flag bits read back with the mask as well.
        assert_eq!(
            decode_bar(0xE000_0008, 0xFF00_0008, None),
            Some(Bar::Memory {
                address: 0xE000_0000,
                size: 0x0100_0000,
                prefetchable: true,
                wide: false
            })
        );
    }

    #[test]
    fn decodes_64_bit_memory_bars() {
        assert!(bar_is_wide(0x0000_000C));
        assert!(!bar_is_wide(0x0000_0008));
        assert!(!bar_is_wide(0x0000_0005));
        assert_eq!(
            decode_bar(0xC000_000C, 0xFFFF_C00C, Some((0x0000_0001, 0xFFFF_FFFF))),
            Some(Bar::Memory {
                address: 0x1_C000_0000,
                size: 0x4000,
                prefetchable: true,
                wide: true
            })
        );
        // A region of 8 GiB only shows in the upper half of the mask.
        assert_eq!(
            decode_bar(0x0000_0004, 0x0000_0004 & 0xF, Some((0x8, 0xFFFF_FFFE))),
            Some(Bar::Memory {
                address: 0x8_0000_0000,
                size: 0x2_0000_0000,
                prefetchable: false,
                wide: true
            })
        );
        // The upper half is required.
        assert_eq!(decode_bar(0xC000_000C, 0xFFFF_C00C, None), None);
    }

    #[test]
    fn decodes_io_bars() {
        assert_eq!(decode_bar(0x0000_C041, 0xFFFF_FFE1, None), Some(Bar::Io { port: 0xC040, size: 32 }));
        // Only 16 bits implemented.
        assert_eq!(decode_bar(0x0000_C041, 0x0000_FFE1, None), Some(Bar::Io { port: 0xC040, size: 32 }));
    }

    #[test]
    fn unimplemented_bars_are_none() {
        assert_eq!(decode_bar(0, 0, None), None);
        assert_eq!(decode_bar(1, 1, None), None);
        assert_eq!(decode_bar(0x4, 0x4, Some((0, 0))), None);
    }
}
