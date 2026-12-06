//! Launching QEMU with OVMF firmware and talking to its QMP control socket.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::{Paths, Result};

/// How to start the virtual machine.
#[derive(Clone, Debug)]
pub struct QemuConfig {
    /// No window; serial output goes to `build/serial.log` only.
    pub headless: bool,
    /// Accelerator: `tcg` (pure emulation, works everywhere) or `whpx`.
    pub accel: String,
    /// CPU model; `None` picks one that suits the accelerator.
    pub cpu: Option<String>,
    /// Guest RAM in MiB.
    pub memory_mib: u32,
    /// TCP port for the QMP control socket, if automation is wanted.
    pub qmp_port: Option<u16>,
    /// Exit instead of rebooting when the guest resets.
    pub no_reboot: bool,
    /// How the disk image is attached: `sata` (the AHCI controller of the
    /// chipset, which is what DuffOS supports), or `nvme` or `usb` to test
    /// how DuffOS copes with a disk it has no driver for.
    pub disk_bus: String,
    /// A sector of the disk that fails, to test how DuffOS copes with it.
    pub disk_fault: Option<DiskFault>,
    /// Further arguments, passed to QEMU as they are.
    pub extra_args: Vec<String>,
}

/// One sector of the disk image that the virtual disk reports an error for
/// whenever a request touches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskFault {
    /// Whether writing fails; otherwise reading does.
    pub write: bool,
    /// The sector, counted from the start of the disk.
    pub sector: u64,
}

impl Default for QemuConfig {
    fn default() -> Self {
        Self {
            headless: false,
            accel: "tcg".into(),
            cpu: None,
            memory_mib: 512,
            qmp_port: None,
            no_reboot: false,
            disk_bus: "sata".into(),
            disk_fault: None,
            extra_args: Vec::new(),
        }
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

/// Starts QEMU on the disk image in `build/`. The working directory of the
/// process is the build directory, so all file arguments are relative.
pub fn spawn(paths: &Paths, config: &QemuConfig) -> Result<Child> {
    let qemu = find_qemu()?;
    let (code, vars_template) = find_firmware(&qemu)?;
    // A fresh variable store for every run keeps boots reproducible.
    fs::copy(&vars_template, paths.build.join("ovmf-vars.fd"))?;

    let mut command = Command::new(&qemu);
    command.current_dir(&paths.build);
    // Under emulation the most complete CPU model is used. Under WHPX the
    // firmware shipped with QEMU crashes on the `max` and `host` models (it
    // reads a model-specific register that Hyper-V does not provide), so a
    // plain model is the default there.
    let default_cpu = if config.accel == "tcg" { "max" } else { "qemu64" };
    let cpu = config.cpu.as_deref().unwrap_or(default_cpu);
    command.args(["-machine", "q35", "-accel", &config.accel, "-cpu", cpu]);
    command.args(["-m", &format!("{}M", config.memory_mib)]);
    command.arg("-drive").arg(format!(
        "if=pflash,format=raw,unit=0,readonly=on,file={}",
        code.display().to_string().replace(',', ",,")
    ));
    command.args(["-drive", "if=pflash,format=raw,unit=1,file=ovmf-vars.fd"]);
    match config.disk_fault {
        None => command.args(["-drive", "id=disk0,if=none,format=raw,file=duffos.img"]),
        Some(fault) => {
            // QEMU's "blkdebug" driver sits between the virtual disk and the
            // image file and fails the requests its rules describe.
            let kind = if fault.write { "write" } else { "read" };
            let rules = format!(
                "[inject-error]\nevent = \"{kind}_aio\"\niotype = \"{kind}\"\nerrno = \"5\"\nsector = \"{}\"\n",
                fault.sector
            );
            fs::write(paths.build.join("blkdebug.conf"), rules)?;
            command.args(["-drive", "id=disk0,if=none,format=raw,file=blkdebug:blkdebug.conf:duffos.img"])
        }
    };
    match config.disk_bus.as_str() {
        // The disk hangs off the AHCI controller built into the Q35 chipset.
        "sata" => command.args(["-device", "ide-hd,drive=disk0,bus=ide.0"]),
        "nvme" => command.args(["-device", "nvme,drive=disk0,serial=duffos0"]),
        "usb" => command.args(["-device", "qemu-xhci", "-device", "usb-storage,drive=disk0"]),
        other => return Err(format!("unknown disk bus {other:?} (use sata, nvme or usb)").into()),
    };
    command.args(&config.extra_args);
    command.args(["-net", "none"]);
    if config.headless {
        command.args(["-display", "none", "-serial", "file:serial.log"]);
        command.stdin(Stdio::null());
    } else {
        // Serial output is shown in the launching terminal and logged.
        command.args(["-chardev", "stdio,id=serial0,logfile=serial.log", "-serial", "chardev:serial0"]);
    }
    if let Some(port) = config.qmp_port {
        command.args(["-qmp", &format!("tcp:127.0.0.1:{port},server=on,wait=off")]);
    }
    if config.no_reboot {
        command.arg("-no-reboot");
    }
    Ok(command.spawn()?)
}

/// A connection to QEMU's machine protocol (QMP).
pub struct Qmp {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

impl Qmp {
    /// Connects to the QMP socket, retrying until QEMU is listening.
    pub fn connect(port: u16, timeout: Duration) -> Result<Self> {
        let deadline = Instant::now() + timeout;
        let stream = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(stream) => break stream,
                Err(error) if Instant::now() >= deadline => {
                    return Err(format!("cannot connect to QMP on port {port}: {error}").into());
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        let mut qmp = Self {
            reader: BufReader::new(stream.try_clone()?),
            writer: stream,
        };
        // Greeting, then capability negotiation.
        let mut greeting = String::new();
        qmp.reader.read_line(&mut greeting)?;
        qmp.execute_raw(r#"{"execute":"qmp_capabilities"}"#)?;
        Ok(qmp)
    }

    /// Sends one JSON command and returns the raw response line.
    fn execute_raw(&mut self, json: &str) -> Result<String> {
        self.writer.write_all(json.as_bytes())?;
        self.writer.write_all(b"\n")?;
        loop {
            let mut line = String::new();
            if self.reader.read_line(&mut line)? == 0 {
                return Err("QMP connection closed".into());
            }
            // Asynchronous events are interleaved with responses; skip them.
            if line.contains("\"event\"") {
                continue;
            }
            if line.contains("\"error\"") {
                return Err(format!("QMP error for {json}: {}", line.trim()).into());
            }
            return Ok(line);
        }
    }

    /// Runs a human monitor command (the syntax of the interactive monitor).
    pub fn hmp(&mut self, command: &str) -> Result<String> {
        let json = format!(
            r#"{{"execute":"human-monitor-command","arguments":{{"command-line":{}}}}}"#,
            json_string(command)
        );
        let response = self.execute_raw(&json)?;
        // HMP reports its own errors as plain text in the return value.
        Ok(response)
    }

    /// Saves a PNG screenshot of the guest display.
    pub fn screenshot(&mut self, file: &str) -> Result<()> {
        let json = format!(
            r#"{{"execute":"screendump","arguments":{{"filename":{},"format":"png"}}}}"#,
            json_string(file)
        );
        self.execute_raw(&json).map(drop)
    }

    /// Asks QEMU to exit.
    pub fn quit(&mut self) {
        let _ = self.execute_raw(r#"{"execute":"quit"}"#);
    }
}
