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
//! option secure-boot [setup]    a firmware with Secure Boot. It has the certificate of the
//!                               scenarios (tests/secure-boot) and refuses what is not
//!                               signed with the key to it, as everything is that this
//!                               scenario puts on a disk; with setup it has no keys, is in
//!                               setup mode and starts everything, which is signed by
//!                               nobody. Where such a firmware is not installed the
//!                               scenario is skipped
//! option signature <whose>      who has signed the kernel and the boot manager that this
//!                               scenario puts on a disk, those of `option boot-files`
//!                               and `option update-file` among them: none, for nobody;
//!                               test, whom the firmware of option secure-boot knows;
//!                               another, whom it does not know; damaged, for test and one
//!                               byte that has changed since
//! option boot-options <words>   what a person has told the kernel, in the file
//!                               \DUFFOS\OPTIONS.TXT on the volume the firmware starts
//!                               from. It is on the disk image, in the ISO image and on
//!                               the further disks that hold the system, whichever the
//!                               machine has, also if they are kept from the scenario
//!                               before; there it stays if the next one says nothing
//! option free-memory <KiB>      how much free memory the kernel has when it begins, whatever the
//!                               firmware and the kernel itself take: a word in the same
//!                               file has it take no more than that and leave the rest
//!                               alone. Whole pages, so a number that is a multiple of 4.
//!                               Only a kernel with the feature crash-test does that. The
//!                               memory of the machine (`option memory`) is what the firmware
//!                               has, and stays as large as it is without this
//! option start-settings <what>  what is in the copy of the settings that the start has to
//!                               know, \DUFFOS\SETTINGS.TXT on the same volume: lines of
//!                               it, as "language = it" "screen size = 1024x768"; damaged,
//!                               one that says Italian and 1024x768 and has a wrong
//!                               checksum; or newer, one that a version to come has
//!                               written. Without it there is none until the system has
//!                               written it
//! option next-start <word>      what the last start of the system has asked this one for,
//!                               where there is no boot manager: \DUFFOS\NEXT.TXT on the
//!                               same volume. safe, choices, recovery or check; or damaged,
//!                               one that says safe and has a wrong checksum
//! ```

use duffos_boot::next::{self, NextStart};
use duffos_boot::options::{FREE_MEMORY, free_memory_in_file};
use duffos_boot::record::Once;
use duffos_boot::sector::SECTOR_BYTES;
use duffos_boot::settings::StartSettings;
use duffos_boot::volume;

use crate::qemu::firmware::SecureBoot;
use crate::secure_boot::Signature;
use crate::{Result, disks};

use super::{Area, ScriptOptions, Words};

pub(super) const AREA: Area = Area {
    options: &[
        ("keep-firmware", keep_firmware),
        ("secure-boot", secure_boot),
        ("signature", signature),
        ("boot-options", boot_options),
        ("free-memory", free_memory),
        ("start-settings", start_settings),
        ("next-start", next_start),
    ],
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

fn signature(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let name = words.text(0)?;
    options.signature = Some(Signature::parse(name).ok_or_else(|| format!("unknown signature {name:?}"))?);
    Ok(())
}

fn boot_options(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    words.text(0)?;
    tell_the_kernel(options, &words.words.join(" "));
    Ok(())
}

fn free_memory(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let kib: u32 = words.number(0)?;
    if kib == 0 || !kib.is_multiple_of(4) {
        return Err(format!("option free-memory: {kib} KiB are not whole pages of 4 KiB").into());
    }
    tell_the_kernel(options, &format!("{FREE_MEMORY}{kib}"));
    Ok(())
}

/// Puts words into the file in which the kernel is told how it is to start, in front of those that
/// another option has put there.
fn tell_the_kernel(options: &mut ScriptOptions, words: &str) {
    let files = &mut options.disk.for_the_kernel;
    match files.iter_mut().find(|(path, _)| *path == volume::OPTIONS) {
        Some((_, contents)) => {
            contents.splice(..0, format!("{words} ").into_bytes());
        }
        None => files.push(disks::boot_options(words)),
    }
}

fn start_settings(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let of = |lines: &[String]| {
        let mut settings = StartSettings::default();
        for line in lines {
            let before = settings;
            settings.take(line);
            if settings == before {
                return Err(format!("option start-settings: {line:?} changes nothing"));
            }
        }
        Ok(settings.bytes())
    };
    let chosen = ["language = it", "screen size = 1024x768"].map(String::from);
    let contents = match words.text(0)? {
        "damaged" => damaged(of(&chosen)?)?,
        "newer" => {
            let mut bytes = of(&chosen)?;
            // The number at the end of the first line says who can read it.
            let at = bytes.iter().position(|&byte| byte == b'\n').ok_or("a file for the start has lines")? - 1;
            bytes[at] = b'9';
            bytes
        }
        _ => of(&words.words)?,
    };
    options.disk.for_the_kernel.push((volume::SETTINGS, contents.to_vec()));
    Ok(())
}

/// A file for the start whose checksum is wrong.
fn damaged(mut bytes: [u8; SECTOR_BYTES]) -> Result<[u8; SECTOR_BYTES]> {
    // The last digit of the checksum.
    let at = bytes.iter().rposition(|&byte| byte == b'\n').ok_or("a file for the start has lines")? - 1;
    bytes[at] = if bytes[at] == b'0' { b'1' } else { b'0' };
    Ok(bytes)
}

fn next_start(options: &mut ScriptOptions, words: &Words) -> Result<()> {
    let contents = match words.text(0)? {
        "damaged" => damaged(next::bytes(Some(Once::Safe)))?,
        word => {
            let once = NextStart::from_word(word).and_then(NextStart::once);
            next::bytes(Some(once.ok_or_else(|| format!("no start does {word:?}"))?))
        }
    };
    options.disk.for_the_kernel.push((volume::NEXT, contents.to_vec()));
    Ok(())
}

fn check_options(options: &ScriptOptions) -> Result<()> {
    let media = options.config.disks.media;
    let has_system = media.has_disk_image() || media.has_iso() || options.disk.has_further_system();
    if !options.disk.for_the_kernel.is_empty() && !has_system {
        return Err(
            "option boot-options, free-memory, start-settings and next-start need a disk or an ISO image with the system".into()
        );
    }
    let is_limited = options.disk.for_the_kernel.iter().any(|(_, contents)| free_memory_in_file(contents).is_some());
    if is_limited && !options.features.iter().any(|features| features.split(',').any(|name| name == "crash-test")) {
        return Err("option free-memory needs a kernel with the feature crash-test".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use duffos_boot::sector::SectorError;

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
        assert_eq!(asked, [None, Some(&crate::qemu::firmware::SECURE_BOOT)]);
    }

    #[test]
    fn a_firmware_that_asks_for_signatures_gets_them() {
        for (script, signature) in [
            ("sleep 5\n", Signature::Nobody),
            ("option secure-boot\n", Signature::Test),
            ("option secure-boot setup\n", Signature::Nobody),
            ("option signature none\noption secure-boot\n", Signature::Nobody),
            ("option secure-boot\noption signature another\n", Signature::Another),
            ("option signature damaged\n", Signature::Damaged),
        ] {
            assert_eq!(options(script).unwrap().signature(), signature, "{script:?}");
        }
        assert!(options("option signature\n").is_err());
        assert!(options("option signature microsoft\n").is_err());
    }

    #[test]
    fn what_the_kernel_is_told_needs_a_place_to_be_in() {
        let told = |script: &str| options(script).map(|options| options.disk.for_the_kernel);
        assert_eq!(told("option boot-options safe root=1234\n").unwrap(), [("/DUFFOS/OPTIONS.TXT", b"safe root=1234\r\n".to_vec())]);
        for script in [
            "option media iso\n",
            "option media target\noption target-disk 160 installed\n",
            "option media target\noption target-disk 160 windows\noption target-disk 160 system\n",
        ] {
            assert!(told(&format!("{script}option boot-options safe\n")).is_ok(), "{script:?}");
        }
        assert!(told("option boot-options\n").is_err());
        assert!(told("option start-settings\n").is_err());
        for refused in ["", " firmware", " nothing"] {
            assert!(told(&format!("option next-start{refused}\n")).is_err(), "{refused}");
        }
        assert_eq!(told("option next-start safe\n").unwrap(), [(volume::NEXT, next::bytes(Some(Once::Safe)).to_vec())]);
        assert_eq!(next::parse(&told("option next-start damaged\n").unwrap()[0].1), Err(SectorError::Checksum));
        assert!(told("option media target\noption target-disk 160 windows\noption boot-options safe\n").is_err());
    }

    #[test]
    fn a_kernel_for_tests_is_told_how_much_memory_it_has() {
        let told = |script: &str| options(script).map(|options| options.disk.for_the_kernel);
        let features = "option features test-mirror,crash-test\n";
        let file = |script: &str| told(&format!("{features}{script}")).unwrap();
        assert_eq!(file("option free-memory 2600\n"), [("/DUFFOS/OPTIONS.TXT", b"free-memory=2600\r\n".to_vec())]);
        assert_eq!(free_memory_in_file(&file("option free-memory 2600\n")[0].1), Some(2600));
        // What another option tells it goes into the same file.
        for script in ["option boot-options safe\noption free-memory 12\n", "option free-memory 12\noption boot-options safe\n"] {
            let files = file(script);
            assert_eq!(files.len(), 1, "{script:?}");
            assert_eq!(free_memory_in_file(&files[0].1), Some(12), "{script:?}");
            assert!(duffos_boot::options::Options::from_file(&files[0].1).safe, "{script:?}");
        }
        for wrong in ["", " 0", " 2602", " 2.5", " -4", " 4M"] {
            assert!(told(&format!("{features}option free-memory{wrong}\n")).is_err(), "{wrong:?}");
        }
        // Any other kernel would take all there is, and nobody would notice.
        for features in ["", "option features test-mirror\n", "option features crash-tests\n"] {
            assert!(told(&format!("{features}option free-memory 2600\n")).is_err(), "{features:?}");
        }
    }

    #[test]
    fn the_start_finds_the_settings_that_the_script_names() {
        let found = |what: &str| -> Result<std::result::Result<StartSettings, SectorError>> {
            let told = options(&format!("option start-settings {what}\n"))?.disk.for_the_kernel;
            assert_eq!((told.len(), told[0].0), (1, "/DUFFOS/SETTINGS.TXT"));
            Ok(StartSettings::parse(&told[0].1))
        };
        let said = found("\"language = it\" \"processors = 2\"").unwrap().unwrap();
        assert_eq!(said.to_string(), "screen automatic, 2 processors, language it, keyboard us");
        assert_eq!(found("damaged").unwrap(), Err(SectorError::Checksum));
        assert_eq!(found("newer").unwrap(), Err(SectorError::Kind(9)));
        // What the file does not know, and what holds in any case, shows nothing.
        assert!(found("\"scale = 150\"").is_err());
        assert!(found("\"language = en\"").is_err());
    }
}
