//! QMP: the control socket of a running QEMU.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use crate::Result;

/// A connection to QEMU's machine protocol (QMP).
pub struct Qmp {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

/// One of several screens of a machine.
#[derive(Debug, PartialEq, Eq)]
pub struct Screen {
    /// The display adapter it is on, by its `id`.
    pub device: String,
    /// Which one, on an adapter with several: counted from 0.
    pub head: u32,
}

/// The command that saves the picture of a screen in a file.
fn screendump(file: &str, format: &str, screen: Option<&Screen>) -> String {
    let from = screen.map(|Screen { device, head }| format!(r#","device":{},"head":{head}"#, json_string(device)));
    format!(
        r#"{{"execute":"screendump","arguments":{{"filename":{},"format":"{format}"{}}}}}"#,
        json_string(file),
        from.unwrap_or_default()
    )
}

/// What a processor of the machine is at, as `info registers` tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Processor {
    /// The address of the instruction it is at.
    place: String,
    /// It takes no interrupts.
    masked: bool,
    /// It waits for an interrupt (`hlt`).
    halted: bool,
}

impl Processor {
    /// Whether it has nothing to do, `before` being what it was at when it
    /// was last looked at. One that the system does not use is kept by the
    /// firmware in a loop that takes no interrupts and goes nowhere.
    fn rests(&self, before: Option<&Processor>) -> bool {
        self.halted || (self.masked && before.is_some_and(|before| before.masked && before.place == self.place))
    }

    /// Whether none of the processors has anything to do.
    pub fn all_rest(now: &[Processor], before: &[Processor]) -> bool {
        !now.is_empty() && now.iter().enumerate().all(|(index, processor)| processor.rests(before.get(index)))
    }
}

/// Reads the answer to `info registers -a`: "RIP=...", "RFL=..." and
/// "HLT=..." of each processor, among much else.
fn processors_in(answer: &str) -> Option<Vec<Processor>> {
    /// The flag that says whether a processor takes interrupts.
    const INTERRUPTS: u64 = 1 << 9;
    let value = |text: &str, name: &str| -> Option<String> {
        let rest = &text[text.find(name)? + name.len()..];
        Some(rest.chars().take_while(char::is_ascii_hexdigit).collect())
    };
    let each = answer.split("CPU#").skip(1).map(|processor| {
        Some(Processor {
            place: value(processor, "RIP=")?,
            masked: u64::from_str_radix(&value(processor, "RFL=")?, 16).ok()? & INTERRUPTS == 0,
            halted: value(processor, "HLT=")? == "1",
        })
    });
    each.collect()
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
    /// when `Console::qmp_port` names the listener's port, and greets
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

    /// Presses a button of the mouse and leaves it down, or lets it go, by the
    /// name QEMU has for it: for those that the monitor does not know.
    pub fn button_event(&mut self, button: &str, down: bool) -> Result<()> {
        let json = format!(
            r#"{{"execute":"input-send-event","arguments":{{"events":[{{"type":"btn","data":{{"down":{down},"button":{}}}}}]}}}}"#,
            json_string(button)
        );
        self.execute_raw(&json).map(drop)
    }

    /// Has the tablet of the machine say that the pointer is at a pixel of a
    /// screen of this size.
    pub fn pointer_event(&mut self, at: (i32, i32), screen: (i32, i32)) -> Result<()> {
        // A tablet of QEMU counts to 32767 over the whole screen, and this is
        // how QEMU turns the pointer of its own window into that.
        let share = |at: i32, length: i32| at * 0x7FFF / length;
        let (x, y) = (share(at.0, screen.0), share(at.1, screen.1));
        let axis = |name: &str, value: i32| format!(r#"{{"type":"abs","data":{{"axis":"{name}","value":{value}}}}}"#);
        let json = format!(r#"{{"execute":"input-send-event","arguments":{{"events":[{},{}]}}}}"#, axis("x", x), axis("y", y));
        self.execute_raw(&json).map(drop)
    }

    /// Saves a PNG screenshot of the guest display: of the first screen, or
    /// of the one named.
    pub fn screenshot(&mut self, file: &str, screen: Option<&Screen>) -> Result<()> {
        self.execute_raw(&screendump(file, "png", screen)).map(drop)
    }

    /// Saves what the guest display shows as a PPM file: its pixels as they
    /// are, for whoever looks at them with a program.
    pub fn pixels(&mut self, file: &str) -> Result<()> {
        self.execute_raw(&screendump(file, "ppm", None)).map(drop)
    }

    /// What each processor of the machine is at in this moment. Only under
    /// emulation does QEMU know it.
    pub fn processors(&mut self) -> Result<Vec<Processor>> {
        let answer = self.hmp("info registers -a")?;
        processors_in(&answer).ok_or_else(|| "QEMU does not say what the processors are at".into())
    }

    /// Asks QEMU to exit.
    pub fn quit(&mut self) {
        let _ = self.execute_raw(r#"{"execute":"quit"}"#);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_rests_when_every_processor_does() {
        let answer = |processors: &[(&str, &str, u8)]| {
            let each = processors.iter().enumerate().map(|(number, (place, flags, halted))| {
                format!(r"\r\nCPU#{number}\r\nRAX=0 RBX=1\r\nRIP={place} RFL={flags} [---Z-P-] CPL=0 HLT={halted}\r\nES =0000")
            });
            processors_in(&format!(r#"{{"return": "{}"}}"#, each.collect::<String>())).unwrap()
        };
        let one = answer(&[("000000001dbb23c2", "00000246", 1)]);
        assert_eq!(one, [Processor { place: "000000001dbb23c2".into(), masked: false, halted: true }]);
        assert!(Processor::all_rest(&one, &[]));
        // One of two works.
        let two = answer(&[("1dbb23c2", "00000246", 1), ("40001000", "00000202", 0)]);
        assert!(!Processor::all_rest(&two, &two));
        // One that nobody uses stands in the loop of the firmware; it has to
        // be seen there twice.
        let unused = answer(&[("1dbb23c2", "00000246", 1), ("1fb6b030", "00000046", 0)]);
        assert!(!Processor::all_rest(&unused, &[]));
        assert!(Processor::all_rest(&unused, &unused));
        // With its interrupts off, but somewhere else: it works.
        let moved = answer(&[("1dbb23c2", "00000246", 1), ("1fb6c777", "00000046", 0)]);
        assert!(!Processor::all_rest(&moved, &unused));
        // Not an answer to that question.
        assert!(!Processor::all_rest(&processors_in(r#"{"return": ""}"#).unwrap(), &[]));
        assert_eq!(processors_in("CPU#0 RIP=0"), None);
    }

    #[test]
    fn a_picture_is_asked_for_of_the_first_screen_or_of_one_that_is_named() {
        assert_eq!(
            screendump("a \"b\".png", "png", None),
            r#"{"execute":"screendump","arguments":{"filename":"a \"b\".png","format":"png"}}"#
        );
        let second = Screen { device: "two".into(), head: 1 };
        assert_eq!(
            screendump("shot.png", "png", Some(&second)),
            r#"{"execute":"screendump","arguments":{"filename":"shot.png","format":"png","device":"two","head":1}}"#
        );
    }
}
