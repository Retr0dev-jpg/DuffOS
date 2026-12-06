//! Scripted QEMU sessions: boot DuffOS headless, drive it with keyboard and
//! mouse input, take screenshots and check the serial log and the disk image.
//!
//! A script is a text file with one command per line (`#` starts a comment):
//!
//! ```text
//! option cpu <model>            CPU model (default: max, or qemu64 with whpx)
//! option accel <name>           accelerator: tcg (default) or whpx
//! option memory <MiB>           guest RAM (default: 512)
//! option features <list>        kernel cargo features
//! option no-reboot              make QEMU exit when the guest resets
//! option media <what>           what the machine starts from: disk (default, the disk
//!                               image), iso (the ISO image in a CD drive, no disk),
//!                               iso+disk (the ISO in a CD drive, started first, and
//!                               the disk image) or iso-as-disk (the ISO image as the
//!                               contents of a disk, as on a USB stick)
//! option disk-bus <bus>         attach the disk by sata (default), nvme or usb
//! option disk-fault <kind> <n>  make every read (kind "read") or write ("write")
//!                               that touches sector <n> fail: of the disk, or of
//!                               the ISO image where there is no disk image; sectors
//!                               are counted in units of 512 bytes
//! option zero-sector <n>        fill sector <n> of the disk image with zeros before
//!                               the machine starts, to damage what is stored there
//! option qemu <arguments>       further QEMU arguments, passed on as they are
//! option keep-image             reuse build/duffos.img instead of rebuilding it
//!
//! wait-serial "<text>" [secs]   wait until new serial output contains <text>
//! wait-log "<text>" [secs]      wait until the serial log contains <text> anywhere
//! expect-serial "<text>"        fail unless the serial log contains <text>
//! reject-serial "<text>"        fail if the serial log contains <text>
//! sleep <ms>
//! key <name>                    press a key, QEMU names: ret, esc, up, ctrl-c ...
//! type "<text>"                 type text on a US keyboard
//! line "<text>"                 type text and press Enter
//! mouse-move <dx> <dy>          relative mouse movement
//! mouse-down | mouse-up | mouse-click
//! mouse-wheel <dz>
//! shot <name>                   screenshot to build/shots/<name>.png
//! monitor "<command>"           raw QEMU monitor command
//! wait-exit [secs]              wait for QEMU to exit by itself
//! quit                          stop QEMU now
//! host-ls "<dir>"               list a directory of the data partition (after exit)
//! host-file "<path>" "<text>"   fail unless the guest file contains <text>
//! host-missing "<path>"         fail if the guest path exists
//! ```

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use crate::qemu::{self, DiskFault, Qmp, QemuConfig};
use crate::{Paths, Result, image};

const QMP_PORT: u16 = 45454;
const KEY_HOLD_MS: u64 = 30;
const KEY_GAP_MS: u64 = 45;

/// Options a script can set before the virtual machine starts.
pub struct ScriptOptions {
    pub config: QemuConfig,
    pub features: Option<String>,
    pub keep_image: bool,
    /// Sectors of the disk image to fill with zeros before the start.
    pub zero_sectors: Vec<u64>,
}

struct Command {
    line_number: usize,
    name: String,
    args: Vec<String>,
}

/// Splits a line into words; double quotes group words and `\"`, `\\` and
/// `\n` are recognized inside them.
fn tokenize(line: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
        } else if ch == '#' {
            break;
        } else if ch == '"' {
            chars.next();
            let mut token = String::new();
            loop {
                match chars.next() {
                    None => return Err("unterminated string".into()),
                    Some('"') => break,
                    Some('\\') => match chars.next() {
                        Some('n') => token.push('\n'),
                        Some(other) => token.push(other),
                        None => return Err("unterminated escape".into()),
                    },
                    Some(other) => token.push(other),
                }
            }
            tokens.push(token);
        } else {
            let mut token = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() {
                    break;
                }
                token.push(ch);
                chars.next();
            }
            tokens.push(token);
        }
    }
    Ok(tokens)
}

/// Maps a character to the QEMU `sendkey` name that types it on a US layout.
fn key_for(ch: char) -> Option<String> {
    let name = match ch {
        'a'..='z' | '0'..='9' => return Some(ch.to_string()),
        'A'..='Z' => return Some(format!("shift-{}", ch.to_ascii_lowercase())),
        ' ' => "spc",
        '\n' => "ret",
        '\t' => "tab",
        '-' => "minus",
        '_' => "shift-minus",
        '=' => "equal",
        '+' => "shift-equal",
        '[' => "bracket_left",
        '{' => "shift-bracket_left",
        ']' => "bracket_right",
        '}' => "shift-bracket_right",
        ';' => "semicolon",
        ':' => "shift-semicolon",
        '\'' => "apostrophe",
        '"' => "shift-apostrophe",
        '`' => "grave_accent",
        '~' => "shift-grave_accent",
        '\\' => "backslash",
        '|' => "shift-backslash",
        ',' => "comma",
        '<' => "shift-comma",
        '.' => "dot",
        '>' => "shift-dot",
        '/' => "slash",
        '?' => "shift-slash",
        '!' => "shift-1",
        '@' => "shift-2",
        '#' => "shift-3",
        '$' => "shift-4",
        '%' => "shift-5",
        '^' => "shift-6",
        '&' => "shift-7",
        '*' => "shift-8",
        '(' => "shift-9",
        ')' => "shift-0",
        _ => return None,
    };
    Some(name.to_string())
}

fn parse(text: &str) -> Result<(ScriptOptions, Vec<Command>)> {
    let mut options = ScriptOptions {
        config: QemuConfig {
            headless: true,
            qmp_port: Some(QMP_PORT),
            ..QemuConfig::default()
        },
        features: None,
        keep_image: false,
        zero_sectors: Vec::new(),
    };
    let mut commands = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        let mut tokens = tokenize(line).map_err(|e| format!("line {line_number}: {e}"))?;
        if tokens.is_empty() {
            continue;
        }
        let name = tokens.remove(0);
        if name == "option" {
            let value = |i: usize| -> Result<&String> {
                tokens.get(i).ok_or_else(|| format!("line {line_number}: missing option value").into())
            };
            match tokens.first().map(String::as_str) {
                Some("cpu") => options.config.cpu = Some(value(1)?.clone()),
                Some("accel") => options.config.accel = value(1)?.clone(),
                Some("memory") => options.config.memory_mib = value(1)?.parse()?,
                Some("features") => options.features = Some(value(1)?.clone()),
                Some("no-reboot") => options.config.no_reboot = true,
                Some("media") => {
                    options.config.media = qemu::Media::parse(value(1)?)
                        .ok_or_else(|| format!("line {line_number}: unknown media {:?}", tokens[1]))?;
                }
                Some("disk-bus") => options.config.disk_bus = value(1)?.clone(),
                Some("disk-fault") => {
                    let write = match value(1)?.as_str() {
                        "read" => false,
                        "write" => true,
                        other => {
                            return Err(format!("line {line_number}: unknown kind of disk fault {other:?}").into());
                        }
                    };
                    let sector = value(2)?.parse()?;
                    options.config.disk_fault = Some(DiskFault { write, sector });
                }
                Some("zero-sector") => options.zero_sectors.push(value(1)?.parse()?),
                Some("qemu") => options.config.extra_args.extend(tokens[1..].iter().cloned()),
                Some("keep-image") => options.keep_image = true,
                other => return Err(format!("line {line_number}: unknown option {other:?}").into()),
            }
        } else {
            commands.push(Command { line_number, name, args: tokens });
        }
    }
    Ok((options, commands))
}

/// Kills the virtual machine when the script ends, however it ends.
struct Vm {
    child: Child,
}

impl Vm {
    fn has_exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Runner<'a> {
    paths: &'a Paths,
    vm: Vm,
    qmp: Qmp,
    serial_log: PathBuf,
    /// Serial output up to this byte offset has been consumed by `wait-serial`.
    serial_cursor: usize,
    image: PathBuf,
    /// Whether the machine has the disk image, for the host to look at.
    has_disk_image: bool,
    started: Instant,
}

impl Runner<'_> {
    /// The serial log so far. DuffOS ends its lines with CR LF; here they
    /// end with a plain line feed, so that a script can write `\n` to check
    /// that one line directly follows another.
    fn serial(&self) -> String {
        String::from_utf8_lossy(&fs::read(&self.serial_log).unwrap_or_default()).replace("\r\n", "\n")
    }

    fn say(&self, text: &str) {
        println!("[{:7.2}s] {text}", self.started.elapsed().as_secs_f64());
    }

    /// Waits for `text` on the serial port. Normally only output that
    /// follows the text of the previous wait counts, which checks the order
    /// of events. With `anywhere` the whole log counts: for the output of
    /// two tasks, whose order is not fixed.
    fn wait_serial(&mut self, text: &str, timeout: Duration, anywhere: bool) -> Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            let log = self.serial();
            if anywhere {
                if log.contains(text) {
                    return Ok(());
                }
            } else if let Some(position) = log.get(self.serial_cursor..).and_then(|rest| rest.find(text)) {
                self.serial_cursor += position + text.len();
                return Ok(());
            }
            if self.vm.has_exited() {
                return Err(format!("QEMU exited while waiting for serial text {text:?}").into());
            }
            if Instant::now() >= deadline {
                return Err(format!("timed out waiting for serial text {text:?}").into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn send_key(&mut self, key: &str) -> Result<()> {
        self.qmp.hmp(&format!("sendkey {key} {KEY_HOLD_MS}"))?;
        std::thread::sleep(Duration::from_millis(KEY_HOLD_MS + KEY_GAP_MS));
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        for ch in text.chars() {
            let key = key_for(ch).ok_or_else(|| format!("cannot type character {ch:?}"))?;
            self.send_key(&key)?;
        }
        Ok(())
    }

    fn require_exited(&mut self) -> Result<()> {
        if !self.has_disk_image {
            Err("host-* commands look at the disk image, which this machine does not have".into())
        } else if self.vm.has_exited() {
            Ok(())
        } else {
            Err("host-* commands need QEMU to have exited (use wait-exit or quit first)".into())
        }
    }

    fn run(&mut self, command: &Command) -> Result<()> {
        let arg = |index: usize| -> Result<&str> {
            command
                .args
                .get(index)
                .map(String::as_str)
                .ok_or_else(|| format!("{}: missing argument {}", command.name, index + 1).into())
        };
        let seconds = |index: usize, default: u64| -> Result<Duration> {
            Ok(Duration::from_secs(match command.args.get(index) {
                Some(value) => value.parse()?,
                None => default,
            }))
        };
        match command.name.as_str() {
            "wait-serial" => self.wait_serial(arg(0)?, seconds(1, 90)?, false)?,
            "wait-log" => self.wait_serial(arg(0)?, seconds(1, 90)?, true)?,
            "expect-serial" => {
                if !self.serial().contains(arg(0)?) {
                    return Err(format!("serial log does not contain {:?}", arg(0)?).into());
                }
            }
            "reject-serial" => {
                if self.serial().contains(arg(0)?) {
                    return Err(format!("serial log contains {:?}", arg(0)?).into());
                }
            }
            "sleep" => std::thread::sleep(Duration::from_millis(arg(0)?.parse()?)),
            "key" => self.send_key(arg(0)?)?,
            "type" => self.type_text(arg(0)?)?,
            "line" => {
                self.type_text(arg(0)?)?;
                self.send_key("ret")?;
            }
            "mouse-move" => {
                let (dx, dy): (i32, i32) = (arg(0)?.parse()?, arg(1)?.parse()?);
                self.qmp.hmp(&format!("mouse_move {dx} {dy}"))?;
                std::thread::sleep(Duration::from_millis(60));
            }
            "mouse-wheel" => {
                let dz: i32 = arg(0)?.parse()?;
                self.qmp.hmp(&format!("mouse_move 0 0 {dz}"))?;
                std::thread::sleep(Duration::from_millis(60));
            }
            "mouse-down" => {
                self.qmp.hmp("mouse_button 1")?;
                std::thread::sleep(Duration::from_millis(60));
            }
            "mouse-up" => {
                self.qmp.hmp("mouse_button 0")?;
                std::thread::sleep(Duration::from_millis(60));
            }
            "mouse-click" => {
                self.qmp.hmp("mouse_button 1")?;
                std::thread::sleep(Duration::from_millis(80));
                self.qmp.hmp("mouse_button 0")?;
                std::thread::sleep(Duration::from_millis(80));
            }
            "shot" => {
                let file = format!("shots/{}.png", arg(0)?);
                self.qmp.screenshot(&file)?;
                self.say(&format!("screenshot saved to build/{file}"));
            }
            "monitor" => {
                let output = self.qmp.hmp(arg(0)?)?;
                self.say(&format!("monitor: {}", output.trim()));
            }
            "wait-exit" => {
                let deadline = Instant::now() + seconds(0, 60)?;
                while !self.vm.has_exited() {
                    if Instant::now() >= deadline {
                        return Err("timed out waiting for QEMU to exit".into());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            "quit" => {
                self.qmp.quit();
                let deadline = Instant::now() + Duration::from_secs(10);
                while !self.vm.has_exited() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            "host-ls" => {
                self.require_exited()?;
                for (name, is_dir, size) in image::list_guest_dir(&self.image, arg(0)?)? {
                    let kind = if is_dir { "<DIR>".to_string() } else { size.to_string() };
                    self.say(&format!("  {kind:>10}  {name}"));
                }
            }
            "host-file" => {
                self.require_exited()?;
                let contents = image::read_guest_file(&self.image, arg(0)?)?;
                let contents = String::from_utf8_lossy(&contents);
                if !contents.contains(arg(1)?) {
                    return Err(format!("guest file {} does not contain {:?}", arg(0)?, arg(1)?).into());
                }
            }
            "host-missing" => {
                self.require_exited()?;
                let path = arg(0)?.trim_matches('/');
                let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                let exists = image::list_guest_dir(&self.image, dir)
                    .map(|entries| entries.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(name)))
                    .unwrap_or(false);
                if exists {
                    return Err(format!("guest path {} still exists", arg(0)?).into());
                }
            }
            other => return Err(format!("unknown command {other:?}").into()),
        }
        let _ = self.paths;
        Ok(())
    }
}

/// The QEMU accelerator a script asks for.
pub fn accelerator(script: &Path) -> Result<String> {
    let text = fs::read_to_string(script)
        .map_err(|e| format!("cannot read script {}: {e}", script.display()))?;
    Ok(parse(&text)?.0.config.accel)
}

/// Fills one 512-byte sector of the disk image with zeros.
fn zero_sector(image: &Path, sector: u64) -> Result<()> {
    use std::io::{Seek, SeekFrom, Write};

    const SECTOR_BYTES: u64 = 512;
    let mut file = fs::OpenOptions::new().write(true).open(image)?;
    let sectors = file.metadata()?.len() / SECTOR_BYTES;
    if sector >= sectors {
        return Err(format!("sector {sector} is not on the disk image, which has {sectors} sectors").into());
    }
    file.seek(SeekFrom::Start(sector * SECTOR_BYTES))?;
    file.write_all(&[0; SECTOR_BYTES as usize])?;
    Ok(())
}

/// Runs a script file. Returns an error describing the first failed step.
pub fn run_script(paths: &Paths, script: &Path) -> Result<()> {
    let text = fs::read_to_string(script)
        .map_err(|e| format!("cannot read script {}: {e}", script.display()))?;
    let (options, commands) = parse(&text)?;

    let image = paths.build.join("duffos.img");
    let media = options.config.media;
    if media.has_disk_image() {
        if !(options.keep_image && image.is_file()) {
            crate::make_image(paths, options.features.as_deref())?;
        }
        for &sector in &options.zero_sectors {
            zero_sector(&image, sector)?;
        }
    } else if options.keep_image || !options.zero_sectors.is_empty() {
        return Err("keep-image and zero-sector need the disk image (media disk or iso+disk)".into());
    }
    if media.has_iso() {
        crate::make_iso(paths, options.features.as_deref())?;
    }
    let serial_log = paths.build.join("serial.log");
    let _ = fs::remove_file(&serial_log);
    fs::create_dir_all(paths.build.join("shots"))?;

    let child = qemu::spawn(paths, &options.config)?;
    let mut vm = Vm { child };
    let qmp = match Qmp::connect(QMP_PORT, Duration::from_secs(20)) {
        Ok(qmp) => qmp,
        Err(error) => {
            let exited = vm.has_exited();
            return Err(format!("{error} (QEMU exited: {exited})").into());
        }
    };
    let mut runner = Runner {
        paths,
        vm,
        qmp,
        serial_log,
        serial_cursor: 0,
        image,
        has_disk_image: media.has_disk_image(),
        started: Instant::now(),
    };

    for command in &commands {
        runner.say(&format!("{} {}", command.name, command.args.join(" ")));
        if let Err(error) = runner.run(command) {
            return Err(format!(
                "{}:{}: {} failed: {error}",
                script.display(),
                command.line_number,
                command.name
            )
            .into());
        }
    }
    runner.say("script finished");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_handles_quotes_and_comments() {
        assert_eq!(tokenize(r#"line "ls /docs" # list"#).unwrap(), ["line", "ls /docs"]);
        assert_eq!(tokenize(r#"type "say \"hi\"""#).unwrap(), ["type", "say \"hi\""]);
        assert_eq!(tokenize("   ").unwrap(), Vec::<String>::new());
        assert!(tokenize(r#"type "open"#).is_err());
    }

    #[test]
    fn every_printable_ascii_character_can_be_typed() {
        for byte in 0x20u8..0x7F {
            assert!(key_for(byte as char).is_some(), "no key for {:?}", byte as char);
        }
    }

    #[test]
    fn options_are_separated_from_commands() {
        let (options, commands) = parse("option cpu qemu64\noption no-reboot\nsleep 5\n").unwrap();
        assert_eq!(options.config.cpu.as_deref(), Some("qemu64"));
        assert!(options.config.no_reboot);
        assert_eq!(commands.len(), 1);
        assert!(parse("option bogus\n").is_err());

        let (options, _) = parse("option zero-sector 83968\noption zero-sector 83976\n").unwrap();
        assert_eq!(options.zero_sectors, [83968, 83976]);
        assert!(parse("option zero-sector first\n").is_err());

        assert_eq!(options.config.media, qemu::Media::Disk);
        let (options, _) = parse("option media iso+disk\n").unwrap();
        assert_eq!(options.config.media, qemu::Media::IsoAndDisk);
        assert!(options.config.media.has_disk_image() && options.config.media.has_iso());
        assert!(parse("option media floppy\n").is_err());
        assert!(parse("option media\n").is_err());
    }
}
