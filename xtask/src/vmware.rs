//! Files for running DuffOS in VMware Workstation or Player.
//!
//! A folder (`build/vmware/` for `cargo xtask vmware`) gets a complete
//! virtual machine:
//!
//! * `DuffOS.vmx`: the machine (UEFI firmware, one SATA disk, a network
//!   adapter on VMware's NAT network, serial port logged to `serial.log`),
//! * `DuffOS.vmdk`: a small text file that describes the disk,
//! * `DuffOS-flat.vmdk`: the disk contents, a plain copy of `duffos.img`.
//!
//! `cargo xtask vmware --usb` writes a second machine to `build/vmware-usb/`,
//! with a USB controller: its disk is a USB disk and its keyboard a USB
//! keyboard.

use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;

const SECTOR_SIZE: u64 = 512;

/// What both virtual machines have in common.
///
/// * `firmware = "efi"`: DuffOS only boots through UEFI.
/// * `serial0`: COM1, which mirrors the kernel log, is written to a file.
/// * `usb.present = "FALSE"`: no USB controller of the old kinds (UHCI,
///   EHCI), for which DuffOS has no driver.
/// * `ethernet0`: an Intel 82574L (`e1000e`) on VMware's NAT network, which
///   gives the machine an address and the host's way out. `e1000` in its
///   place is an Intel 82545EM, which DuffOS knows as well.
/// * Sound and floppy are left out: the first was never tried in VMware, and DuffOS does not use the other.
const VMX: &str = r#".encoding = "UTF-8"
config.version = "8"
virtualHW.version = "14"
guestOS = "other-64"
firmware = "efi"
uefi.secureBoot.enabled = "FALSE"
numvcpus = "1"
memsize = "512"
pciBridge0.present = "TRUE"
pciBridge4.present = "TRUE"
pciBridge4.virtualDev = "pcieRootPort"
pciBridge4.functions = "8"
serial0.present = "TRUE"
serial0.fileType = "file"
serial0.fileName = "serial.log"
answer.msg.serial.file.open = "Replace"
usb.present = "FALSE"
ethernet0.present = "TRUE"
ethernet0.virtualDev = "e1000e"
ethernet0.connectionType = "nat"
ethernet0.startConnected = "TRUE"
ethernet0.addressType = "generated"
sound.present = "FALSE"
floppy0.present = "FALSE"
vmci0.present = "FALSE"
tools.syncTime = "FALSE"
uuid.action = "create"
"#;

/// The machine of `cargo xtask vmware`: the disk on a SATA (AHCI) controller
/// and no USB controller at all, which makes keyboard and mouse PS/2
/// devices.
const VMX_SATA: &str = r#"displayName = "DuffOS"
sata0.present = "TRUE"
sata0:0.present = "TRUE"
sata0:0.fileName = "DuffOS.vmdk"
"#;

/// The machine of `cargo xtask vmware --usb`: no SATA controller, and a
/// USB 3 controller (xHCI) with the disk as a USB disk on its first port and
/// VMware's USB keyboard. VMware puts three more devices on that controller
/// by itself: a USB mouse without the boot protocol, which DuffOS uses by what
/// it says about its reports (the mouse of the machine remains a PS/2 device
/// besides), and two hubs for devices of the host.
const VMX_USB: &str = r#"displayName = "DuffOS (USB)"
usb_xhci.present = "TRUE"
usb_xhci:0.present = "TRUE"
usb_xhci:0.deviceType = "disk"
usb_xhci:0.fileName = "DuffOS.vmdk"
usb_xhci:0.readonly = "FALSE"
keyboard.vusb.enable = "TRUE"
"#;

/// The configuration of the virtual machine: the one with a USB controller
/// if `usb` is set.
fn vmx(usb: bool) -> String {
    format!("{VMX}{}", if usb { VMX_USB } else { VMX_SATA })
}

/// The descriptor of a disk whose contents are a raw image file.
fn descriptor(sectors: u64, flat_name: &str) -> String {
    // The geometry only matters to BIOS software; it is filled in the way
    // VMware itself does it.
    let cylinders = (sectors / (255 * 63)).max(1);
    format!(
        "# Disk DescriptorFile\n\
         version=1\n\
         CID=fffffffe\n\
         parentCID=ffffffff\n\
         createType=\"monolithicFlat\"\n\
         \n\
         # Extent description\n\
         RW {sectors} FLAT \"{flat_name}\" 0\n\
         \n\
         # The Disk Data Base\n\
         #DDB\n\
         \n\
         ddb.adapterType = \"lsilogic\"\n\
         ddb.geometry.cylinders = \"{cylinders}\"\n\
         ddb.geometry.heads = \"255\"\n\
         ddb.geometry.sectors = \"63\"\n\
         ddb.virtualHWVersion = \"14\"\n"
    )
}

/// Writes the virtual machine for the disk image `image` into the folder
/// `dir` and returns the path of its `.vmx` file: the machine with a USB
/// controller if `usb` is set. A machine that is in that folder already must
/// not be running.
pub fn write_vm(dir: &Path, image: &Path, usb: bool) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let flat_name = "DuffOS-flat.vmdk";
    fs::copy(image, dir.join(flat_name))
        .map_err(|e| format!("cannot write the VMware disk (is the virtual machine still running?): {e}"))?;
    let sectors = fs::metadata(image)?.len() / SECTOR_SIZE;
    fs::write(dir.join("DuffOS.vmdk"), descriptor(sectors, flat_name))?;
    let vmx = dir.join("DuffOS.vmx");
    fs::write(&vmx, self::vmx(usb))?;
    Ok(vmx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_names_the_extent_and_its_size() {
        let text = descriptor(262_144, "disk-flat.vmdk");
        assert!(text.contains("RW 262144 FLAT \"disk-flat.vmdk\" 0\n"));
        assert!(text.contains("createType=\"monolithicFlat\""));
        assert!(text.contains("ddb.geometry.cylinders = \"16\""));
    }

    #[test]
    fn machine_uses_uefi_and_a_sata_disk() {
        let vmx = vmx(false);
        assert!(vmx.contains("firmware = \"efi\""));
        assert!(vmx.contains("sata0:0.fileName = \"DuffOS.vmdk\""));
        assert!(vmx.contains("usb.present = \"FALSE\""));
        assert!(!vmx.contains("usb_xhci"));
        assert!(vmx.lines().all(|line| line.contains(" = \"") && line.ends_with('"')));
    }

    #[test]
    fn both_machines_have_a_network_adapter_on_nat() {
        for usb in [false, true] {
            let vmx = vmx(usb);
            for line in [
                "ethernet0.present = \"TRUE\"",
                "ethernet0.virtualDev = \"e1000e\"",
                "ethernet0.connectionType = \"nat\"",
                "ethernet0.startConnected = \"TRUE\"",
            ] {
                assert!(vmx.lines().any(|found| found == line), "{line} is missing (usb: {usb})");
            }
        }
    }

    #[test]
    fn usb_machine_has_its_disk_on_the_usb_controller() {
        let vmx = vmx(true);
        assert!(vmx.contains("firmware = \"efi\""));
        assert!(vmx.contains("usb_xhci.present = \"TRUE\""));
        assert!(vmx.contains("usb_xhci:0.fileName = \"DuffOS.vmdk\""));
        assert!(vmx.contains("keyboard.vusb.enable = \"TRUE\""));
        assert!(!vmx.contains("sata0"));
        assert!(vmx.lines().all(|line| line.contains(" = \"") && line.ends_with('"')));
        // No setting is given twice.
        let mut keys: Vec<&str> = vmx.lines().filter_map(|line| line.split(" = ").next()).collect();
        keys.sort_unstable();
        assert!(keys.windows(2).all(|pair| pair[0] != pair[1]));
    }
}
