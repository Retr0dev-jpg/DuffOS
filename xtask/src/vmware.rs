//! Files for running DuffOS in VMware Workstation or Player.
//!
//! A folder (`build/vmware/` for `cargo xtask vmware`) gets a complete
//! virtual machine:
//!
//! * `DuffOS.vmx`: the machine (UEFI firmware, one SATA disk, serial port
//!   logged to `serial.log`),
//! * `DuffOS.vmdk`: a small text file that describes the disk,
//! * `DuffOS-flat.vmdk`: the disk contents, a plain copy of `duffos.img`.

use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;

const SECTOR_SIZE: u64 = 512;

/// The virtual machine configuration.
///
/// * `firmware = "efi"`: DuffOS only boots through UEFI.
/// * `sata0`: the disk must be on a SATA (AHCI) controller, the only storage
///   controller DuffOS has a driver for.
/// * `serial0`: COM1, which mirrors the kernel log, is written to a file.
/// * No USB controller: keyboard and mouse then are PS/2 devices, which is
///   what DuffOS has drivers for.
/// * Network, sound and floppy are left out because DuffOS does not use them.
const VMX: &str = r#".encoding = "UTF-8"
config.version = "8"
virtualHW.version = "14"
displayName = "DuffOS"
guestOS = "other-64"
firmware = "efi"
uefi.secureBoot.enabled = "FALSE"
numvcpus = "1"
memsize = "512"
pciBridge0.present = "TRUE"
pciBridge4.present = "TRUE"
pciBridge4.virtualDev = "pcieRootPort"
pciBridge4.functions = "8"
sata0.present = "TRUE"
sata0:0.present = "TRUE"
sata0:0.fileName = "DuffOS.vmdk"
serial0.present = "TRUE"
serial0.fileType = "file"
serial0.fileName = "serial.log"
answer.msg.serial.file.open = "Replace"
usb.present = "FALSE"
ethernet0.present = "FALSE"
sound.present = "FALSE"
floppy0.present = "FALSE"
vmci0.present = "FALSE"
tools.syncTime = "FALSE"
uuid.action = "create"
"#;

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
/// `dir` and returns the path of its `.vmx` file. A machine that is in that
/// folder already must not be running.
pub fn write_vm(dir: &Path, image: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let flat_name = "DuffOS-flat.vmdk";
    fs::copy(image, dir.join(flat_name))
        .map_err(|e| format!("cannot write the VMware disk (is the virtual machine still running?): {e}"))?;
    let sectors = fs::metadata(image)?.len() / SECTOR_SIZE;
    fs::write(dir.join("DuffOS.vmdk"), descriptor(sectors, flat_name))?;
    let vmx = dir.join("DuffOS.vmx");
    fs::write(&vmx, VMX)?;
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
        assert!(VMX.contains("firmware = \"efi\""));
        assert!(VMX.contains("sata0:0.fileName = \"DuffOS.vmdk\""));
        assert!(VMX.lines().all(|line| line.contains(" = \"") && line.ends_with('"')));
    }
}
