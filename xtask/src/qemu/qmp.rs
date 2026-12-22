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

    /// Saves a PNG screenshot of the guest display.
    pub fn screenshot(&mut self, file: &str) -> Result<()> {
        self.screendump(file, "png")
    }

    /// Saves what the guest display shows as a PPM file: its pixels as they
    /// are, for whoever looks at them with a program.
    pub fn pixels(&mut self, file: &str) -> Result<()> {
        self.screendump(file, "ppm")
    }

    fn screendump(&mut self, file: &str, format: &str) -> Result<()> {
        let json = format!(
            r#"{{"execute":"screendump","arguments":{{"filename":{},"format":"{format}"}}}}"#,
            json_string(file)
        );
        self.execute_raw(&json).map(drop)
    }

    /// Asks QEMU to exit.
    pub fn quit(&mut self) {
        let _ = self.execute_raw(r#"{"execute":"quit"}"#);
    }
}
