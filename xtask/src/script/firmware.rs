//! The firmware of the machine, and what it finds beside the system:
//!
//! ```text
//! option keep-firmware          go on with the variables of the firmware that the
//!                               scenario before this one left, with the order in which
//!                               it starts things among them: the same computer,
//!                               switched on again. A disk it does not know yet comes
//!                               last. Without it they are new, as on another computer,
//!                               and it is told to try the drives in the order of
//!                               `option target-disk`. It goes with the same firmware
//!                               as in the scenario before
//! option secure-boot [setup]    a firmware with Secure Boot. It has keys for tests and
//!                               refuses what is not signed with them, as the kernel is
//!                               not; with setup it has no keys, is in setup mode and
//!                               starts everything. Where such a firmware is not
//!                               installed the scenario is skipped
//! option boot-options <words>   what a person has told the kernel, in the file
//!                               \DUFFOS\OPTIONS.TXT on the volume the firmware starts
//!                               from. It is on the disk image, in the ISO image and on
//!                               the further disks that hold the system, whichever the
//!                               machine has, also if they are kept from the scenario
//!                               before; there it stays if the next one says nothing
//! ```

use crate::Result;
use crate::qemu::firmware::SecureBoot;

use super::{Area, ScriptOptions, Words};

pub(super) const AREA: Area = Area {
    options: &[("keep-firmware", keep_firmware), ("secure-boot", secure_boot), ("boot-options", boot_options)],
    steps: &[],
    check_options,
    check_step: |_, _| Ok(()),
};

fn keep_firmware(options: &mut ScriptOptions, _: &Words) -> Result<()> {
    options.config.firmware.keep_variables = true;
    Ok(())
}

fn secure_boot(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let kind = match words.words.first().map(String::as_str) {
        None => SecureBoot::TestKeys,
        Some("setup") => SecureBoot::SetupMode,
        Some(other) => return Err(format!("option secure-boot knows setup, not {other:?}").into()),
    };
    options.config.firmware.secure_boot = Some(kind);
    Ok(())
}

fn boot_options(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    words.text(0)?;
    options.disk.boot_options = Some(words.words.join(" "));
    Ok(())
}

fn check_options(options: &ScriptOptions) -> Result<()> {
    let media = options.config.disks.media;
    let has_system = media.has_disk_image() || media.has_iso() || options.disk.has_further_system();
    if options.disk.boot_options.is_some() && !has_system {
        return Err("option boot-options needs a disk or an ISO image with the system".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    fn options(script: &str) -> Result<ScriptOptions> {
        Ok(parse(script)?.0)
    }

    #[test]
    fn a_machine_has_the_firmware_its_script_names() {
        let firmware = |script: &str| options(script).unwrap().config.firmware;
        assert_eq!(firmware("sleep 5\n"), Default::default());
        assert!(firmware("option keep-firmware\n").keep_variables);
        assert_eq!(firmware("option secure-boot\n").secure_boot, Some(SecureBoot::TestKeys));
        assert_eq!(firmware("option secure-boot setup\n").secure_boot, Some(SecureBoot::SetupMode));
        assert!(options("option secure-boot off\n").is_err());

        // Whether there is such a firmware here is asked before it starts.
        let asked = options("option secure-boot setup\n").unwrap();
        let asked: Vec<_> = asked.asked_of_qemu().map(|(_, need)| need).collect();
        assert_eq!(asked, [None, Some(SecureBoot::SetupMode.need())]);
    }

    #[test]
    fn what_the_kernel_is_told_needs_a_place_to_be_in() {
        let told = |script: &str| options(script).map(|options| options.disk.boot_options);
        assert_eq!(told("option boot-options safe root=1234\n").unwrap().as_deref(), Some("safe root=1234"));
        for script in [
            "option media iso\n",
            "option media target\noption target-disk 160 installed\n",
            "option media target\noption target-disk 160 windows\noption target-disk 160 system\n",
        ] {
            assert!(told(&format!("{script}option boot-options safe\n")).is_ok(), "{script:?}");
        }
        assert!(told("option boot-options\n").is_err());
        assert!(told("option media target\noption target-disk 160 windows\noption boot-options safe\n").is_err());
    }
}
