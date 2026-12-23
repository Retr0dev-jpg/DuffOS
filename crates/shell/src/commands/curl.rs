//! `curl`: fetches what an `http://` address names, to the screen or into a
//! file.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_fs::WriteMode;
use duffos_net::http::{self, Body, Head, Request, Scheme, Url};
use duffos_net::words;

use super::Command;
use crate::net::{NetError, STEP_MS, address_of, connected, interrupted};
use crate::output::Output;
use crate::{Outcome, Shell};

/// How long `curl` waits for a connection, and for more of an answer.
const CONNECT_MS: u64 = 10_000;
const SILENCE_MS: u64 = 15_000;
/// `curl` reads in pieces of this size.
const READ_BYTES: usize = 4096;

pub(super) const CURL: Command = Command {
    name: "curl",
    arguments: "[-o <file>] <address>",
    summary: "fetch what an http:// address names (-o: into a file)",
    run: curl,
};

/// Who `curl` says it is.
fn agent() -> String {
    format!("curl (DuffOS {})", env!("CARGO_PKG_VERSION"))
}

/// What `curl` does with the body of an answer.
enum Target {
    /// Shows it, or writes it where the output of the command goes.
    Output,
    /// Writes it to this file: its path as typed, and as the system
    /// reads it.
    File { shown: String, path: String },
}

/// The connection of one `curl`, closed when the command is over.
struct Connection<'a, 'b> {
    output: &'a mut Output<'b>,
    number: u32,
}

impl Drop for Connection<'_, '_> {
    fn drop(&mut self) {
        self.output.env().net_close(self.number);
    }
}

/// Why `curl` stopped before it had everything.
enum Stopped {
    /// Ctrl+C, or the output takes no more.
    ByUser,
    /// With these words.
    Because(String),
}

/// Sends the request and reads the answer. Returns how many bytes of the
/// body were handed on, and what stopped it if it was not whole.
fn fetch(url: &Url, connection: &mut Connection<'_, '_>, target: &Target) -> (u64, Option<Stopped>) {
    let number = connection.number;
    let request = Request { url, agent: &agent(), range: None }.to_string();
    let mut unsent = request.as_bytes();
    while !unsent.is_empty() {
        match connection.output.env().net_send(number, unsent, STEP_MS) {
            Ok(sent) => unsent = &unsent[sent.min(unsent.len())..],
            Err(NetError::TimedOut) if !connection.output.stopped() => {}
            Err(NetError::TimedOut | NetError::Interrupted) => {
                interrupted(connection.output);
                return (0, Some(Stopped::ByUser));
            }
            Err(error) => return (0, Some(Stopped::Because(error.to_string()))),
        }
    }

    let mut head_bytes: Vec<u8> = Vec::new();
    let mut body: Option<Body> = None;
    let mut buffer = [0u8; READ_BYTES];
    let mut silent_ms = 0;
    let mut failed: Option<String> = None;
    // How many bytes of the body went where they were to go.
    let mut handed = 0u64;
    loop {
        if connection.output.stopped() {
            return (handed, Some(Stopped::ByUser));
        }
        let read = match connection.output.env().net_receive(number, &mut buffer, STEP_MS) {
            Ok(read) => read,
            Err(NetError::TimedOut) => {
                silent_ms += STEP_MS;
                if silent_ms >= SILENCE_MS {
                    let words = format!("the server sent nothing for {}", words::span((SILENCE_MS / 1000) as u32));
                    return (handed, Some(Stopped::Because(words)));
                }
                continue;
            }
            Err(NetError::Interrupted) => {
                interrupted(connection.output);
                return (handed, Some(Stopped::ByUser));
            }
            Err(error) => return (handed, Some(Stopped::Because(error.to_string()))),
        };
        silent_ms = 0;
        if read == 0 {
            // The server has closed the connection.
            return match body {
                Some(body) => (handed, body.end().err().map(|error| Stopped::Because(error.to_string()))),
                None => (0, Some(Stopped::Because(http::HttpError::CutShort.to_string()))),
            };
        }
        let mut input = &buffer[..read];
        if body.is_none() {
            head_bytes.extend_from_slice(input);
            match Head::parse(&head_bytes) {
                Ok(None) => continue,
                Ok(Some((head, length))) => {
                    if !head.is_ok() {
                        let words = match &head.location {
                            Some(location) => format!(
                                "the server answered {}: what was asked for is at {location} (curl does not follow)",
                                head.status_words()
                            ),
                            None => format!("the server answered {}", head.status_words()),
                        };
                        return (0, Some(Stopped::Because(words)));
                    }
                    if let Target::File { path, .. } = target
                        && let Err(error) = connection.output.env().write(path, &[], WriteMode::Replace)
                    {
                        return (0, Some(Stopped::Because(format!("the file cannot be written ({error})"))));
                    }
                    body = Some(Body::new(head.framing));
                    head_bytes.drain(..length);
                    input = &[];
                }
                Err(error) => return (0, Some(Stopped::Because(error.to_string()))),
            }
        }
        let Some(reading) = &mut body else {
            continue;
        };
        // What came behind the head in the same piece comes first.
        let rest = core::mem::take(&mut head_bytes);
        let output = &mut *connection.output;
        let mut sink = |bytes: &[u8]| match target {
            Target::Output => {
                output.bytes(bytes);
                handed += bytes.len() as u64;
            }
            Target::File { path, .. } => {
                if failed.is_some() {
                    return;
                }
                match output.env().write(path, bytes, WriteMode::Append) {
                    Ok(()) => handed += bytes.len() as u64,
                    Err(error) => failed = Some(format!("the file cannot be written ({error})")),
                }
            }
        };
        let fed = reading.feed(&rest, &mut sink).and_then(|()| reading.feed(input, &mut sink));
        if let Some(words) = failed.take() {
            return (handed, Some(Stopped::Because(words)));
        }
        if let Err(error) = fed {
            return (handed, Some(Stopped::Because(error.to_string())));
        }
        if reading.is_done() {
            return (handed, None);
        }
    }
}

fn curl(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut address = None;
    let mut file = None;
    let mut rest = arguments.iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "-o" => match rest.next() {
                Some(path) if file.is_none() => file = Some(path.as_str()),
                _ => {
                    output.usage_error("-o takes the name of a file, once");
                    return Outcome::Continue;
                }
            },
            word if address.is_none() && !word.starts_with('-') => address = Some(word),
            word => {
                output.usage_error(format_args!("unexpected argument \"{word}\""));
                return Outcome::Continue;
            }
        }
    }
    let Some(address) = address else {
        output.usage_error("missing address");
        return Outcome::Continue;
    };
    let url = match Url::parse(address) {
        Ok(url) if url.scheme == Scheme::Https => {
            output.error(address, "DuffOS cannot do HTTPS yet; only addresses that begin with http:// can be fetched");
            return Outcome::Continue;
        }
        Ok(url) => url,
        Err(error) => {
            output.error(address, error);
            return Outcome::Continue;
        }
    };
    let target = match file {
        None => Target::Output,
        Some(shown) => match shell.resolve(shown) {
            Ok(path) => Target::File {
                shown: String::from(shown),
                path,
            },
            Err(error) => {
                output.error(shown, error);
                return Outcome::Continue;
            }
        },
    };
    let status = output.env().net_status();
    if !connected(&status, output) {
        return Outcome::Continue;
    }
    let Some(server) = address_of(&url.host, output) else {
        return Outcome::Continue;
    };
    let started = output.env().now_ms();
    let number = match output.env().net_connect(server, url.port, CONNECT_MS) {
        Ok(number) => number,
        Err(NetError::Interrupted) => {
            interrupted(output);
            return Outcome::Continue;
        }
        Err(NetError::TimedOut) => {
            output.error(&url.server(), "the server does not answer");
            return Outcome::Continue;
        }
        Err(error) => {
            output.error(&url.server(), error);
            return Outcome::Continue;
        }
    };
    let mut connection = Connection { output, number };
    let (taken, stopped) = fetch(&url, &mut connection, &target);
    let output = &mut *connection.output;
    if matches!(target, Target::Output) {
        output.end_of_bytes();
    }
    let passed_ms = output.env().now_ms().saturating_sub(started).max(1);
    match (&target, stopped) {
        (Target::Output, None | Some(Stopped::ByUser)) => {}
        (Target::Output, Some(Stopped::Because(words))) => output.failure(words),
        (Target::File { shown, .. }, None) => output.text(&format!(
            "Wrote {} to {shown} in {} ({}).\n",
            words::amount(taken),
            if passed_ms < 1000 { format!("{passed_ms} ms") } else { words::span((passed_ms / 1000) as u32) },
            words::rate(taken.saturating_mul(1000) / passed_ms)
        )),
        (Target::File { .. }, Some(stopped)) if taken == 0 => {
            if let Stopped::Because(words) = stopped {
                output.failure(words);
            }
        }
        (Target::File { shown, .. }, Some(stopped)) => {
            let why = match stopped {
                Stopped::ByUser => String::from("stopped"),
                Stopped::Because(words) => words,
            };
            output.failure(format_args!(
                "{why}; {shown} holds the first {} and is not whole",
                words::amount(taken)
            ));
        }
    }
    Outcome::Continue
}
