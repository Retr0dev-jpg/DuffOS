//! Launching QEMU with OVMF firmware and talking to its QMP control socket.

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::Result;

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
    /// The port of this computer that QEMU connects its control socket
    /// (QMP) to, if automation is wanted: the runner listens there.
    pub qmp_port: Option<u16>,
    /// Exit instead of rebooting when the guest resets.
    pub no_reboot: bool,
    /// What the machine starts from.
    pub media: Media,
    /// How the disk is attached: `sata` (the AHCI controller of the
    /// chipset), `usb` (a USB disk on the USB controller, which talks to
    /// it at the speed of USB 3), `usb2` (the same on a USB controller
    /// that has no USB 3 ports), or `nvme` to test how DuffOS copes with a
    /// disk it has no driver for.
    pub disk_bus: String,
    /// The devices on the ports of the USB controller, by the names of
    /// [`USB_DEVICES`]. `None` for a machine without a USB controller,
    /// which it has anyway if its disk is a USB disk.
    pub usb: Option<Vec<String>>,
    /// A sector of the disk that fails, to test how DuffOS copes with it.
    pub disk_fault: Option<DiskFault>,
    /// What the network adapter is connected to, if the machine has one.
    pub network: Network,
    /// The model of the network adapter, by a name of [`ADAPTERS`].
    pub adapter: String,
    /// Further arguments, passed to QEMU as they are.
    pub extra_args: Vec<String>,
}

/// The network of a virtual machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// The machine has no network adapter.
    None,
    /// QEMU's own network: a DHCP server gives 10.0.2.15, the gateway is
    /// 10.0.2.2 and answers a ping. `closed` keeps the machine from the
    /// host and from the internet; otherwise it reaches both through the
    /// host's network.
    User { closed: bool },
    /// The other end of the cable is a program that listens on this port
    /// of the host and takes the frames: the lab of the scenarios.
    Lab { port: u16 },
}

/// The network adapters a machine can have, by the name QEMU has for
/// them. DuffOS has a driver for the first three.
pub const ADAPTERS: &[&str] = &["e1000", "e1000e", "e1000-82545em", "rtl8139", "virtio-net-pci"];
/// The names QEMU knows the adapter and its network by: `set_link` takes
/// the first.
pub const ADAPTER_ID: &str = "nic0";
const NETWORK_ID: &str = "net0";
/// The address of the adapter: the one QEMU gives its first adapter, said
/// here so that the logs of every run name the same.
pub const ADAPTER_MAC: &str = "52:54:00:12:34:56";

/// QEMU's options for the network of a machine.
pub fn network_arguments(network: Network, adapter: &str) -> Result<Vec<String>> {
    let backend = match network {
        Network::None => return Ok(vec!["-net".into(), "none".into()]),
        Network::User { closed } => format!("user,id={NETWORK_ID}{}", if closed { ",restrict=on" } else { "" }),
        Network::Lab { port } => format!("socket,id={NETWORK_ID},connect=127.0.0.1:{port}"),
    };
    if !ADAPTERS.contains(&adapter) {
        return Err(format!("unknown network adapter {adapter:?} (use one of: {})", ADAPTERS.join(", ")).into());
    }
    // "romfile=": the firmware gets no driver for the adapter. It has
    // nothing to start from there, and QEMU then needs no file with such a
    // driver, which not every package of QEMU brings along.
    Ok(vec![
        "-netdev".into(),
        backend,
        "-device".into(),
        format!("{adapter},netdev={NETWORK_ID},id={ADAPTER_ID},mac={ADAPTER_MAC},romfile="),
    ])
}

/// What a virtual machine starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    /// The disk image.
    Disk,
    /// The ISO image in a CD drive; there is no disk.
    Iso,
    /// The ISO image in a CD drive, which the firmware starts from, and the
    /// disk image as well.
    IsoAndDisk,
    /// The ISO image as the contents of a disk, the way it is on a USB
    /// stick it was written to. The file itself is not written to.
    IsoAsDisk,
}

impl Media {
    /// The name a script uses for it.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "disk" => Some(Media::Disk),
            "iso" => Some(Media::Iso),
            "iso+disk" => Some(Media::IsoAndDisk),
            "iso-as-disk" => Some(Media::IsoAsDisk),
            _ => None,
        }
    }

    /// Whether the machine has the disk image.
    pub fn has_disk_image(self) -> bool {
        matches!(self, Media::Disk | Media::IsoAndDisk)
    }

    /// Whether the machine has the ISO image, in whichever form.
    pub fn has_iso(self) -> bool {
        self != Media::Disk
    }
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
            media: Media::Disk,
            disk_bus: "sata".into(),
            usb: None,
            disk_fault: None,
            network: Network::None,
            adapter: ADAPTERS[0].into(),
            extra_args: Vec::new(),
        }
    }
}

/// The name QEMU knows the USB controller by. Its ports are the bus
/// `xhci.0`.
const USB_CONTROLLER: &str = "xhci";
/// What a script calls the disk when it is a USB disk.
pub const USB_DISK: &str = "disk";
/// The controller has four sockets. When the last one is about to be
/// taken, QEMU plugs a hub into it by itself and puts the device behind
/// that, which is not what a script that lists devices asks for.
pub const USB_SOCKETS: usize = 4;

/// The USB devices a machine can have, by the name scripts use, and the
/// QEMU device each one stands for.
pub const USB_DEVICES: &[(&str, &str)] = &[
    // Full speed, which is the most that keyboards and mice usually do.
    ("keyboard", "usb-kbd,usb_version=1"),
    ("mouse", "usb-mouse,usb_version=1"),
    // The same at high speed.
    ("fast-keyboard", "usb-kbd"),
    ("fast-mouse", "usb-mouse"),
    // A pointing device that reports positions and has no boot protocol.
    ("tablet", "usb-tablet"),
    // A device that says it is a mouse with the boot protocol and refuses
    // the request to use it.
    ("pen-tablet", "usb-wacom-tablet"),
    ("hub", "usb-hub"),
    // A device of a kind DuffOS has no driver for.
    ("network", "usb-net"),
];

/// The name QEMU knows a USB device by, from the name a script uses.
pub fn usb_device_id(name: &str) -> String {
    format!("usb-{name}")
}

/// The description of a USB device for QEMU's `-device` option or its
/// `device_add` command, from the name a script uses.
pub fn usb_device(name: &str) -> Option<String> {
    let (_, device) = USB_DEVICES.iter().find(|(known, _)| *known == name)?;
    Some(format!("{device},id={},bus={USB_CONTROLLER}.0", usb_device_id(name)))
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

/// Finds out whether QEMU can use the accelerator `accel` on this computer.
/// Returns `None` if it can, and what QEMU said about it otherwise.
///
/// QEMU is started with a machine that stays stopped and is told to quit at
/// once, which it only does without an error if it could set the accelerator
/// up. WHPX, for one, needs the Windows Hypervisor Platform: a feature of
/// Windows that may be switched off, and that most virtual machines do not
/// pass on.
pub fn accelerator_problem(accel: &str) -> Result<Option<String>> {
    let qemu = find_qemu()?;
    let mut child = Command::new(&qemu)
        .args(["-machine", "q35", "-accel", accel, "-S", "-display", "none", "-serial", "none"])
        .args(["-net", "none", "-monitor", "stdio"])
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
    // The last line is the one that says why QEMU stopped. It starts with
    // the name QEMU was called by.
    let own_name = format!("{}: ", qemu.display());
    let reason = said.lines().map(str::trim).rfind(|line| !line.is_empty());
    Ok(Some(match reason {
        Some(line) => line.strip_prefix(own_name.as_str()).unwrap_or(line).to_string(),
        None => format!("QEMU exited with {status}"),
    }))
}

/// Starts QEMU on the images in `folder` (`build/`, or the folder of one of
/// several machines that run at once). The folder is the working directory
/// of the process, so all file arguments are relative to it; the variables
/// of the firmware and the serial log are kept there too.
pub fn spawn(folder: &Path, config: &QemuConfig) -> Result<Child> {
    let qemu = find_qemu()?;
    let (code, vars_template) = find_firmware(&qemu)?;
    // A fresh variable store for every run keeps boots reproducible.
    fs::copy(&vars_template, folder.join("ovmf-vars.fd"))?;

    let mut command = Command::new(&qemu);
    command.current_dir(folder);
    // Under emulation the most complete CPU model is used. Under WHPX the
    // firmware shipped with QEMU crashes on the `max` and `host` models (it
    // reads a model-specific register that Hyper-V does not provide), so a
    // plain model is the default there.
    let default_cpu = if config.accel == "tcg" { "max" } else { "qemu64" };
    let cpu = config.cpu.as_deref().unwrap_or(default_cpu);
    command.args(["-machine", "q35", "-accel", &config.accel, "-cpu", cpu]);
    command.args(["-m", &format!("{}M", config.memory_mib)]);
    // The clock of a PC shows the time of the place it stands in, which is
    // also the time the files of the disk image are stamped with.
    command.args(["-rtc", "base=localtime"]);
    command.arg("-drive").arg(format!(
        "if=pflash,format=raw,unit=0,readonly=on,file={}",
        code.display().to_string().replace(',', ",,")
    ));
    command.args(["-drive", "if=pflash,format=raw,unit=1,file=ovmf-vars.fd"]);
    // QEMU's "blkdebug" driver sits between a virtual drive and its image
    // file and fails the requests its rules describe. The fault is on the
    // medium the system has its files on.
    let with_fault = |file: &str| -> Result<String> {
        let Some(fault) = config.disk_fault else {
            return Ok(file.to_string());
        };
        let kind = if fault.write { "write" } else { "read" };
        let rules = [
            "[inject-error]".to_string(),
            format!("event = {:?}", format!("{kind}_aio")),
            format!("iotype = {kind:?}"),
            "errno = \"5\"".to_string(),
            format!("sector = {:?}", fault.sector.to_string()),
            String::new(),
        ];
        fs::write(folder.join("blkdebug.conf"), rules.join("\n"))?;
        Ok(format!("blkdebug:blkdebug.conf:{file}"))
    };
    let (cd_file, disk_file) = match config.media {
        Media::Disk => (None, Some(with_fault("duffos.img")?)),
        Media::Iso => (Some(with_fault("duffos.iso")?), None),
        Media::IsoAndDisk => (Some("duffos.iso".to_string()), Some(with_fault("duffos.img")?)),
        Media::IsoAsDisk => (None, Some(with_fault("duffos.iso")?)),
    };
    // With a CD drive and a disk, the firmware is told which comes first.
    let (cd_order, disk_order) = match config.media {
        Media::IsoAndDisk => (",bootindex=0", ",bootindex=1"),
        _ => ("", ""),
    };
    if let Some(file) = cd_file {
        // The CD drive is on the second port of the chipset's AHCI controller.
        command.arg("-drive").arg(format!("id=cd0,if=none,format=raw,media=cdrom,readonly=on,file={file}"));
        command.arg("-device").arg(format!("ide-cd,drive=cd0,bus=ide.1{cd_order}"));
    }
    let usb_disk = disk_file.is_some() && matches!(config.disk_bus.as_str(), "usb" | "usb2");
    if config.usb.is_some() || usb_disk {
        let devices = config.usb.as_ref().map_or(0, Vec::len) + usb_disk as usize;
        if devices >= USB_SOCKETS {
            return Err(format!(
                "the USB controller takes {} devices and no more: QEMU would put a hub in between",
                USB_SOCKETS - 1
            )
            .into());
        }
        // "p3" is the number of USB 3 ports.
        let ports = if usb_disk && config.disk_bus == "usb2" { ",p3=0" } else { "" };
        command.arg("-device").arg(format!("qemu-xhci,id={USB_CONTROLLER}{ports}"));
    }
    if let Some(file) = disk_file {
        // What is written to the ISO image as a disk goes to a temporary file.
        let snapshot = if config.media == Media::IsoAsDisk { ",snapshot=on" } else { "" };
        command.arg("-drive").arg(format!("id=disk0,if=none,format=raw{snapshot},file={file}"));
        match config.disk_bus.as_str() {
            // The disk hangs off the AHCI controller built into the Q35 chipset.
            "sata" => command.arg("-device").arg(format!("ide-hd,drive=disk0,bus=ide.0{disk_order}")),
            "nvme" => command.arg("-device").arg(format!("nvme,drive=disk0,serial=duffos0{disk_order}")),
            "usb" | "usb2" => {
                let id = usb_device_id(USB_DISK);
                command
                    .arg("-device")
                    .arg(format!("usb-storage,id={id},drive=disk0,bus={USB_CONTROLLER}.0{disk_order}"))
            }
            other => return Err(format!("unknown disk bus {other:?} (use sata, usb, usb2 or nvme)").into()),
        };
    }
    for name in config.usb.iter().flatten() {
        let device = usb_device(name).ok_or_else(|| format!("unknown USB device {name:?}"))?;
        command.arg("-device").arg(device);
    }
    command.args(&config.extra_args);
    command.args(network_arguments(config.network, &config.adapter)?);
    if config.headless {
        command.args(["-display", "none", "-serial", "file:serial.log"]);
        command.stdin(Stdio::null());
    } else {
        // Serial output is shown in the launching terminal and logged.
        command.args(["-chardev", "stdio,id=serial0,logfile=serial.log", "-serial", "chardev:serial0"]);
    }
    if let Some(port) = config.qmp_port {
        // QEMU connects to the runner, which listens on a port the system
        // chose for it, so that several machines can run at once.
        command.args(["-qmp", &format!("tcp:127.0.0.1:{port}")]);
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
    /// Waits until QEMU connects to `listener`, which it does at its start
    /// when `QemuConfig::qmp_port` names the listener's port, and greets
    /// it. `gone` says whether QEMU has ended, as it does when it cannot
    /// start.
    pub fn accept(listener: &TcpListener, timeout: Duration, mut gone: impl FnMut() -> bool) -> Result<Self> {
        listener.set_nonblocking(true)?;
        let deadline = Instant::now() + timeout;
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    if gone() {
                        return Err("QEMU ended before it connected to QMP".into());
                    }
                    if Instant::now() >= deadline {
                        return Err(format!("QEMU did not connect to QMP within {} s", timeout.as_secs()).into());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => return Err(format!("cannot wait for QEMU to connect to QMP: {error}").into()),
            }
        };
        // The listener does not wait; the connection has to.
        stream.set_nonblocking(false)?;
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

    /// Presses a key and leaves it down, or lets it go: for a key that is
    /// held while something else happens, which `sendkey` of the monitor
    /// cannot do. `key` is one of QEMU's names for a key ("ctrl", "shift").
    pub fn key_event(&mut self, key: &str, down: bool) -> Result<()> {
        let json = format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"key","data":{{"down":{down},"key":{{"type":"qcode","data":{}}}}}}}]}}}}"#,
            json_string(key)
        );
        self.execute_raw(&json).map(drop)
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
