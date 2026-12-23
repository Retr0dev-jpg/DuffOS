//! Launching QEMU with OVMF firmware.
//!
//! [`QemuConfig`] says what the machine is like. It has a part for each
//! area: the machine itself and its console are in this file, the disks,
//! the USB ports and the network in one of their own below `qemu/`. Each
//! part knows QEMU's options for what is in it, and
//! [`QemuConfig::arguments`] puts them together. So something new goes into
//! the file of its area; a new area is a file, a field of [`QemuConfig`] and
//! a line in `arguments`.

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::Result;

pub mod disk;
pub mod network;
mod qmp;
pub mod usb;

pub use qmp::Qmp;

/// How to start the virtual machine.
#[derive(Clone, Debug, Default)]
pub struct QemuConfig {
    pub machine: Machine,
    pub disks: disk::Disks,
    pub usb: usb::Usb,
    pub network: network::Networking,
    pub console: Console,
    /// Further arguments, passed to QEMU as they are.
    pub extra_args: Vec<String>,
}

/// The processor and the memory of a machine.
#[derive(Clone, Debug)]
pub struct Machine {
    /// Accelerator: `tcg` (pure emulation, works everywhere) or `whpx`.
    pub accel: String,
    /// CPU model; `None` picks one that suits the accelerator.
    pub cpu: Option<String>,
    /// How many processors it has; `None` leaves it to QEMU, which gives it
    /// one unless the further arguments say otherwise.
    pub processors: Option<u32>,
    /// Guest RAM in MiB.
    pub memory_mib: u32,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            accel: PLAIN_EMULATION.into(),
            cpu: None,
            processors: None,
            memory_mib: 512,
        }
    }
}

impl Machine {
    fn arguments(&self) -> Vec<String> {
        // Under emulation the most complete CPU model is used. Under WHPX the
        // firmware shipped with QEMU crashes on the `max` and `host` models (it
        // reads a model-specific register that Hyper-V does not provide), so a
        // plain model is the default there.
        let default_cpu = if self.accel == PLAIN_EMULATION { "max" } else { "qemu64" };
        let cpu = self.cpu.as_deref().unwrap_or(default_cpu);
        let mut arguments: Vec<String> =
            ["-machine", "q35", "-accel", &self.accel, "-cpu", cpu].map(String::from).into();
        if let Some(processors) = self.processors {
            arguments.extend([PROCESSORS.into(), processors.to_string()]);
        }
        arguments.extend(["-m".into(), format!("{}M", self.memory_mib)]);
        // The clock of a PC shows the time of the place it stands in, which is
        // also the time the files of the disk image are stamped with.
        arguments.extend(["-rtc", "base=localtime"].map(String::from));
        arguments
    }
}

/// How the host sees the machine and steers it.
#[derive(Clone, Debug, Default)]
pub struct Console {
    /// No window; serial output goes to `build/serial.log` only.
    pub headless: bool,
    /// The port of this computer that QEMU connects its control socket
    /// (QMP) to, if automation is wanted: the runner listens there.
    pub qmp_port: Option<u16>,
    /// Exit instead of rebooting when the guest resets.
    pub no_reboot: bool,
}

impl Console {
    fn arguments(&self) -> Vec<String> {
        let mut arguments: Vec<String> = if self.headless {
            ["-display", "none", "-serial", "file:serial.log"].map(String::from).into()
        } else {
            // Serial output is shown in the launching terminal and logged.
            ["-chardev", "stdio,id=serial0,logfile=serial.log", "-serial", "chardev:serial0"].map(String::from).into()
        };
        if let Some(port) = self.qmp_port {
            // QEMU connects to the runner, which listens on a port the system
            // chose for it, so that several machines can run at once.
            arguments.extend(["-qmp".into(), format!("tcp:127.0.0.1:{port}")]);
        }
        if self.no_reboot {
            arguments.push("-no-reboot".into());
        }
        arguments
    }
}

/// The accelerator that is none: part of every QEMU.
pub const PLAIN_EMULATION: &str = "tcg";
/// QEMU's option for the number of processors.
const PROCESSORS: &str = "-smp";
/// The variables of the firmware, in the folder of the machine.
const VARIABLES: &str = "ovmf-vars.fd";

impl QemuConfig {
    /// Whether the further arguments say how many processors the machine
    /// has, and perhaps how they are arranged.
    pub fn names_its_processors(&self) -> bool {
        self.machine.processors.is_some() || self.extra_args.iter().any(|argument| argument == PROCESSORS)
    }

    /// Whether there can be such a machine: one with more devices than it
    /// has ports for is refused. It is asked before anything is built, and
    /// again when the machine starts.
    pub fn check(&self) -> Result<()> {
        self.arguments(Path::new("")).map(drop)
    }

    /// All of QEMU's options. `firmware` is the file with the code of the
    /// firmware; the other files are in the folder of the machine.
    fn arguments(&self, firmware: &Path) -> Result<Vec<String>> {
        let mut arguments = self.machine.arguments();
        arguments.extend([
            "-drive".into(),
            format!("if=pflash,unit=0,readonly=on,{}", disk::raw_file(&firmware.display().to_string())),
            "-drive".into(),
            format!("if=pflash,unit=1,{}", disk::raw_file(VARIABLES)),
        ]);
        let (usb_disks, old_usb) = self.disks.on_usb();
        arguments.extend(self.usb.controller(&usb_disks, old_usb)?);
        arguments.extend(self.disks.arguments()?);
        arguments.extend(self.usb.arguments()?);
        arguments.extend(self.extra_args.iter().cloned());
        arguments.extend(self.network.arguments()?);
        arguments.extend(self.console.arguments());
        Ok(arguments)
    }
}

fn executable_name() -> &'static str {
    if cfg!(windows) { "qemu-system-x86_64.exe" } else { "qemu-system-x86_64" }
}

/// Locates the QEMU system emulator: `$QEMU`, then `PATH`, then the default
/// Windows install directory.
pub fn find_qemu() -> Result<PathBuf> {
    if let Some(path) = env::var_os("QEMU") {
        return Ok(PathBuf::from(path));
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join(executable_name());
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    for dir in [r"C:\Program Files\qemu", r"C:\Program Files (x86)\qemu"] {
        let candidate = Path::new(dir).join(executable_name());
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err("QEMU not found: install it, add it to PATH, or set the QEMU environment variable".into())
}

/// Locates the OVMF code image and the variable-store template.
///
/// `$OVMF_CODE` and `$OVMF_VARS` override the search. Otherwise the firmware
/// shipped with QEMU (`share/edk2-x86_64-code.fd`) and common Linux package
/// locations are tried.
pub fn find_firmware(qemu: &Path) -> Result<(PathBuf, PathBuf)> {
    if let (Some(code), Some(vars)) = (env::var_os("OVMF_CODE"), env::var_os("OVMF_VARS")) {
        return Ok((code.into(), vars.into()));
    }
    let mut candidates: Vec<(PathBuf, PathBuf)> = Vec::new();
    if let Some(dir) = qemu.parent() {
        for share in [dir.join("share"), dir.join("../share/qemu")] {
            candidates.push((share.join("edk2-x86_64-code.fd"), share.join("edk2-i386-vars.fd")));
        }
    }
    for (code, vars) in [
        ("/usr/share/qemu/edk2-x86_64-code.fd", "/usr/share/qemu/edk2-i386-vars.fd"),
        ("/usr/share/OVMF/OVMF_CODE_4M.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"),
        ("/usr/share/OVMF/OVMF_CODE.fd", "/usr/share/OVMF/OVMF_VARS.fd"),
        ("/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2/x64/OVMF_VARS.4m.fd"),
        ("/usr/share/edk2/ovmf/OVMF_CODE.fd", "/usr/share/edk2/ovmf/OVMF_VARS.fd"),
        ("/opt/homebrew/share/qemu/edk2-x86_64-code.fd", "/opt/homebrew/share/qemu/edk2-i386-vars.fd"),
    ] {
        candidates.push((code.into(), vars.into()));
    }
    candidates
        .into_iter()
        .find(|(code, vars)| code.is_file() && vars.is_file())
        .ok_or_else(|| "OVMF firmware not found: set OVMF_CODE and OVMF_VARS".into())
}

/// Something a scenario can need of QEMU that not every QEMU gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Need {
    /// The name a script uses for it.
    pub name: &'static str,
    /// What it is, for the line that says why the scenario is skipped.
    pub what: &'static str,
    /// A QEMU that can give it starts with these arguments, and one that
    /// cannot says so and ends.
    arguments: &'static [&'static str],
}

/// What a scenario can need (`option needs`).
pub const NEEDS: &[Need] = &[
    // Emulation has it since QEMU 9.0; the older ones leave it out of the
    // model `max` and go on, unless they are told to enforce it.
    Need { name: "x2apic", what: "a processor with an x2APIC", arguments: &["-cpu", "max,x2apic=on,enforce"] },
];

/// What stands in the way of a machine with the accelerator `accel` and, if
/// one is named, with `need` on this computer. Returns `None` if nothing
/// does, and otherwise a sentence with what QEMU said about it.
pub fn obstacle(accel: &str, need: Option<&Need>) -> Result<Option<String>> {
    if accel == PLAIN_EMULATION && need.is_none() {
        // Part of every QEMU, and not looked into.
        return Ok(None);
    }
    let arguments = need.map_or(&[][..], |need| need.arguments);
    Ok(refusal(accel, arguments)?.map(|reason| match need {
        None => format!("QEMU cannot use the accelerator {accel} here: {reason}"),
        Some(need) => format!("QEMU cannot give it {} here, with the accelerator {accel}: {reason}", need.what),
    }))
}

/// Finds out whether QEMU starts with the accelerator `accel` and with
/// `arguments` on this computer. Returns `None` if it does, and what QEMU
/// said about it otherwise.
///
/// QEMU is started with a machine that stays stopped and is told to quit at
/// once, which it only does without an error if it could set all of it up.
/// WHPX, for one, needs the Windows Hypervisor Platform: a feature of
/// Windows that may be switched off, and that most virtual machines do not
/// pass on.
fn refusal(accel: &str, arguments: &[&str]) -> Result<Option<String>> {
    let qemu = find_qemu()?;
    let mut child = Command::new(&qemu)
        .args(["-machine", "q35", "-accel", accel, "-S", "-display", "none", "-serial", "none"])
        .args(["-net", "none", "-monitor", "stdio"])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    // The command goes to the monitor. A QEMU that has given up already
    // does not read it, which is fine.
    let mut stdin = child.stdin.take();
    if let Some(stdin) = stdin.as_mut() {
        let _ = stdin.write_all(b"quit\n");
        let _ = stdin.flush();
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            // It neither failed nor quit: it got past the accelerator.
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if status.success() {
        return Ok(None);
    }
    let mut said = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut said);
    }
    Ok(Some(reason_in(&said, &qemu).unwrap_or_else(|| format!("QEMU exited with {status}"))))
}

/// Why QEMU stopped: the last line of what it said. The line starts with the
/// name QEMU was called by or with the last part of it, which is left out.
fn reason_in(said: &str, qemu: &Path) -> Option<String> {
    let line = said.lines().map(str::trim).rfind(|line| !line.is_empty())?;
    let own_name = qemu.file_name()?.to_string_lossy();
    let without = line.split_once(": ").filter(|(name, _)| name.ends_with(&*own_name));
    Some(without.map_or(line, |(_, reason)| reason).to_string())
}

/// Starts QEMU on the images in `folder` (`build/`, or the folder of one of
/// several machines that run at once). The folder is the working directory
/// of the process, so all file arguments are relative to it; the variables
/// of the firmware and the serial log are kept there too.
pub fn spawn(folder: &Path, config: &QemuConfig) -> Result<Child> {
    let qemu = find_qemu()?;
    let (code, vars_template) = find_firmware(&qemu)?;
    let arguments = config.arguments(&code)?;
    // A fresh variable store for every run keeps boots reproducible.
    fs::copy(&vars_template, folder.join(VARIABLES))?;
    config.disks.write_fault_rules(folder)?;

    let mut command = Command::new(&qemu);
    command.current_dir(folder).args(arguments);
    if config.console.headless {
        command.stdin(Stdio::null());
    }
    Ok(command.spawn()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_of_a_scenario_as_qemu_is_told() {
        let config = QemuConfig {
            machine: Machine { processors: Some(4), ..Machine::default() },
            usb: usb::Usb { devices: Some(vec!["mouse".into()]), ..usb::Usb::default() },
            console: Console { headless: true, qmp_port: Some(40000), no_reboot: true },
            extra_args: vec!["-machine".into(), "i8042=off".into()],
            ..QemuConfig::default()
        };
        let lock = if cfg!(unix) { ",file.locking=off" } else { "" };
        let wanted = format!(
            "-machine q35 -accel tcg -cpu max -smp 4 -m 512M -rtc base=localtime \
             -drive if=pflash,unit=0,readonly=on,format=raw{lock},file=code.fd \
             -drive if=pflash,unit=1,format=raw{lock},file=ovmf-vars.fd \
             -device qemu-xhci,id=xhci \
             -drive id=disk0,if=none,format=raw{lock},file=duffos.img -device ide-hd,drive=disk0,bus=ide.0 \
             -device usb-mouse,usb_version=1,id=usb-mouse,bus=xhci.0 \
             -machine i8042=off -net none \
             -display none -serial file:serial.log -qmp tcp:127.0.0.1:40000 -no-reboot"
        );
        assert_eq!(config.arguments(Path::new("code.fd")).unwrap().join(" "), wanted);
    }

    #[test]
    fn a_machine_has_the_cpu_model_that_suits_its_accelerator() {
        let cpu = |accel: &str, cpu: Option<&str>| {
            Machine { accel: accel.into(), cpu: cpu.map(String::from), ..Machine::default() }.arguments()[5].clone()
        };
        assert_eq!(cpu("tcg", None), "max");
        assert_eq!(cpu("whpx", None), "qemu64");
        assert_eq!(cpu("tcg", Some("Nehalem")), "Nehalem");
    }

    #[test]
    fn a_machine_names_its_processors_or_not() {
        let mut config = QemuConfig::default();
        assert!(!config.names_its_processors());
        config.extra_args = ["-smp", "2,sockets=2"].map(String::from).into();
        assert!(config.names_its_processors());
        assert!(!config.machine.arguments().contains(&PROCESSORS.to_string()));
        let config = QemuConfig { machine: Machine { processors: Some(1), ..Machine::default() }, ..config };
        assert!(config.names_its_processors());
    }

    #[test]
    fn the_last_line_says_why_qemu_stopped() {
        let reason = |said: &str| reason_in(said, Path::new("/usr/bin/qemu"));
        assert_eq!(reason("qemu: warning: old\nqemu: no: hypervisor\n\n").as_deref(), Some("no: hypervisor"));
        assert_eq!(reason("/usr/bin/qemu: -accel whpx: invalid").as_deref(), Some("-accel whpx: invalid"));
        assert_eq!(reason("something: else").as_deref(), Some("something: else"));
        assert_eq!(reason("\n"), None);
    }

    #[test]
    fn plain_emulation_is_not_looked_into() {
        assert_eq!(obstacle(PLAIN_EMULATION, None).unwrap(), None);
    }
}
