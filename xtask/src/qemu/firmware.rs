//! The firmware of a virtual machine: which build of OVMF it runs, and the
//! variables of the firmware, where a computer keeps what it starts and in
//! which order.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::Result;

use super::{Need, disk, find_qemu};

/// The firmware of a machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Firmware {
    /// Which build with Secure Boot it is; `None` for the one that every
    /// other machine has, which does not know about it.
    pub secure_boot: Option<SecureBoot>,
    /// Whether the machine goes on with the variables that the one before it
    /// left in the folder: the same computer, switched on again. Otherwise
    /// they are new, as on a computer that has never been started, which
    /// keeps every start the same.
    pub keep_variables: bool,
}

/// What a firmware with Secure Boot thinks of what it is to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecureBoot {
    /// It has keys, and starts nothing that is not signed with one of them.
    /// They are the keys for tests that come with the firmware of Debian and
    /// Ubuntu, whose private half anybody can have.
    TestKeys,
    /// It has no keys, and starts everything until it is given one.
    SetupMode,
}

impl SecureBoot {
    /// What a scenario needs that has this firmware.
    pub fn need(self) -> &'static Need {
        match self {
            SecureBoot::TestKeys => &WITH_TEST_KEYS,
            SecureBoot::SetupMode => &IN_SETUP_MODE,
        }
    }
}

/// QEMU's options for a firmware that keeps its variables from the system:
/// only code that runs in system management mode can write to them.
const GUARDED_VARIABLES: [&str; 4] =
    ["-machine", "smm=on", "-global", "driver=cfi.pflash01,property=secure,value=on"];

static WITH_TEST_KEYS: Need = Need {
    name: "secure-boot",
    what: "a machine for Secure Boot",
    arguments: &GUARDED_VARIABLES,
    firmware: Some(SecureBoot::TestKeys),
};
static IN_SETUP_MODE: Need = Need {
    name: "secure-boot setup",
    firmware: Some(SecureBoot::SetupMode),
    ..WITH_TEST_KEYS
};

/// The variables of the firmware, in the folder of the machine.
const VARIABLES: &str = "ovmf-vars.fd";

impl Firmware {
    /// QEMU's options for it; `code` is the file it is in.
    pub(super) fn arguments(&self, code: &Path) -> Vec<String> {
        let mut arguments: Vec<String> = Vec::new();
        if self.secure_boot.is_some() {
            arguments.extend(GUARDED_VARIABLES.map(String::from));
        }
        arguments.extend([
            "-drive".into(),
            format!("if=pflash,unit=0,readonly=on,{}", disk::raw_file(&code.display().to_string())),
            "-drive".into(),
            format!("if=pflash,unit=1,{}", disk::raw_file(VARIABLES)),
        ]);
        arguments
    }

    /// Puts the variables into the folder of the machine, unless it is to go
    /// on with those that are there, and returns the file with the code.
    pub(super) fn prepare(&self, qemu: &Path, folder: &Path) -> Result<PathBuf> {
        let (code, new_variables) = match self.secure_boot {
            None => find(qemu)?,
            Some(kind) => find_secure(qemu, kind).ok_or_else(|| missing(kind))?,
        };
        let variables = folder.join(VARIABLES);
        if !(self.keep_variables && variables.is_file()) {
            fs::copy(&new_variables, &variables)?;
        }
        Ok(code)
    }
}

/// Folders of a system that QEMU's own copy of the firmware is in.
const OF_QEMU: [&str; 2] = ["/usr/share/qemu", "/opt/homebrew/share/qemu"];

/// The folders in which the firmware can be that has come with `qemu`.
fn shares(qemu: &Path) -> Vec<PathBuf> {
    let beside = qemu.parent().map(|folder| [folder.join("share"), folder.join("../share/qemu")]);
    beside.into_iter().flatten().chain(OF_QEMU.map(PathBuf::from)).collect()
}

/// The first pair of files that is there.
fn first_there(pairs: impl IntoIterator<Item = (PathBuf, PathBuf)>) -> Option<(PathBuf, PathBuf)> {
    pairs.into_iter().find(|(code, variables)| code.is_file() && variables.is_file())
}

fn as_paths((code, variables): (&str, &str)) -> (PathBuf, PathBuf) {
    (code.into(), variables.into())
}

/// Locates the code of the firmware and its variables as they are when it is
/// new.
///
/// `$OVMF_CODE` and `$OVMF_VARS` override the search. Otherwise the firmware
/// shipped with QEMU (`share/edk2-x86_64-code.fd`) and common Linux package
/// locations are tried.
fn find(qemu: &Path) -> Result<(PathBuf, PathBuf)> {
    if let (Some(code), Some(variables)) = (env::var_os("OVMF_CODE"), env::var_os("OVMF_VARS")) {
        return Ok((code.into(), variables.into()));
    }
    let of_qemu =
        shares(qemu).into_iter().map(|share| (share.join("edk2-x86_64-code.fd"), share.join("edk2-i386-vars.fd")));
    let of_packages = [
        ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
        ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
        ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
        ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
    ];
    first_there(of_qemu.chain(of_packages.map(as_paths)))
        .ok_or_else(|| "OVMF firmware not found: set OVMF_CODE and OVMF_VARS".into())
}

/// The same for a build with Secure Boot. `None` if there is none here with
/// what `kind` asks for.
fn find_secure(qemu: &Path, kind: SecureBoot) -> Option<(PathBuf, PathBuf)> {
    match kind {
        SecureBoot::TestKeys => first_there([as_paths((
            "/usr/share/OVMF/OVMF_CODE_4M.secboot.fd",
            "/usr/share/OVMF/OVMF_VARS_4M.snakeoil.fd",
        ))]),
        SecureBoot::SetupMode => {
            let of_qemu = shares(qemu)
                .into_iter()
                .map(|share| (share.join("edk2-x86_64-secure-code.fd"), share.join("edk2-i386-vars.fd")));
            let of_packages = [
                ("/usr/share/OVMF/OVMF_CODE_4M.secboot.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
                ("/usr/share/edk2/ovmf/OVMF_CODE.secboot.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
            ];
            first_there(of_qemu.chain(of_packages.map(as_paths)))
        }
    }
}

/// What is said where a firmware with Secure Boot is missing.
fn missing(kind: SecureBoot) -> String {
    let with = match kind {
        SecureBoot::TestKeys => "keys for tests",
        SecureBoot::SetupMode => "no keys",
    };
    format!("a firmware with Secure Boot and {with} is not installed here; the package ovmf of Debian and Ubuntu has it")
}

/// What is said if the firmware `kind` is not there, for a scenario that
/// needs it.
pub(super) fn obstacle(kind: SecureBoot) -> Result<Option<String>> {
    let is_there = find_secure(&find_qemu()?, kind).is_some();
    Ok((!is_there).then(|| missing(kind)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_firmware_with_secure_boot_guards_its_variables() {
        let arguments = |secure_boot| {
            let firmware = Firmware { secure_boot, ..Firmware::default() };
            firmware.arguments(Path::new("code.fd")).join(" ").replace(",file.locking=off", "")
        };
        let drives = "-drive if=pflash,unit=0,readonly=on,format=raw,file=code.fd \
                      -drive if=pflash,unit=1,format=raw,file=ovmf-vars.fd";
        assert_eq!(arguments(None), drives);
        for kind in [SecureBoot::TestKeys, SecureBoot::SetupMode] {
            let guarded = "-machine smm=on -global driver=cfi.pflash01,property=secure,value=on";
            assert_eq!(arguments(Some(kind)), format!("{guarded} {drives}"));
            assert_eq!(kind.need().firmware, Some(kind));
            assert!(missing(kind).starts_with("a firmware with Secure Boot and "));
        }
    }

    #[test]
    fn the_first_firmware_with_both_files_is_taken() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let (there, also) = (here.join("Cargo.toml"), here.join("src"));
        let nowhere = here.join("no-firmware.fd");
        let pairs = [
            (nowhere.clone(), there.clone()),
            (there.clone(), nowhere.clone()),
            // A folder is none.
            (there.clone(), also),
            (there.clone(), there.clone()),
        ];
        assert_eq!(first_there(pairs.clone()), Some((there.clone(), there)));
        assert_eq!(first_there(pairs[..3].iter().cloned()), None);
        let beside = ["/opt/qemu/bin/share", "/opt/qemu/bin/../share/qemu"].map(PathBuf::from);
        assert_eq!(shares(Path::new("/opt/qemu/bin/qemu"))[..2], beside);
    }
}
