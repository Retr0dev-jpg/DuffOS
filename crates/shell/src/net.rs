//! The commands for the network: `ipconfig`, `ping`, `nslookup`, `arp`,
//! `netstat` and `curl`.
//!
//! They have the names such commands have in Windows, and say what they
//! find in the words of DuffOS. Like every command they reach the system
//! through [`Env`] only, so the tests of this crate run them against a
//! network that is made up.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::WriteMode;
use duffos_net::http::{self, Body, Head, Url};
use duffos_net::peers::End;
use duffos_net::status::Clock;
use duffos_net::{Ipv4, Source, State, Status, words};

use crate::commands::no_arguments;
use crate::output::Output;
use crate::{Outcome, Shell};

/// Why something on the network did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetError {
    /// No adapter, no cable or no address.
    NoNetwork,
    /// The name servers say that there is no such name.
    NameNotKnown,
    /// The computer knows no name server to ask.
    NoNameServer,
    /// Nobody answered in time.
    TimedOut,
    /// The other computer does not take connections on that port.
    Refused,
    /// The connection is over.
    Closed,
    /// The user asked to stop (Ctrl+C).
    Interrupted,
    /// The system does not let this be done: the address is set by hand
    /// and cannot be renewed or given back.
    NotAllowed,
    /// Anything else, in the words of the system.
    Other(String),
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NetError::NoNetwork => "the network is not connected",
            NetError::NameNotKnown => "no computer of that name is known",
            NetError::NoNameServer => "the computer knows no name server to ask",
            NetError::TimedOut => "no answer came in time",
            NetError::Refused => "the other computer refused the connection",
            NetError::Closed => "the connection was closed",
            NetError::Interrupted => "stopped",
            NetError::NotAllowed => "the system does not allow it",
            NetError::Other(words) => words,
        })
    }
}

/// How long a name may take: long enough for the second name server to
/// be asked when the first one is silent.
const NAME_MS: u64 = 12_000;
/// How long one echo request waits for its answer, and how long `ping`
/// waits before the next one.
const PING_MS: u64 = 2_000;
const PING_GAP_MS: u64 = 1_000;
/// How many echo requests `ping` sends unless told otherwise.
const PING_COUNT: u32 = 4;
/// How long `curl` waits for a connection, and for more of an answer.
const CONNECT_MS: u64 = 10_000;
const SILENCE_MS: u64 = 15_000;
/// A wait is made of steps of this length, so that Ctrl+C is seen.
const STEP_MS: u64 = 200;
/// `curl` reads in pieces of this size.
const READ_BYTES: usize = 4096;
/// The width of the first column of `ipconfig`.
const LABEL: usize = 18;
/// What `ipconfig /renew` and `/release` say where nobody gave the address.
const BY_HAND: &str = "the address is set by hand; there is no DHCP server to ask (Settings, page Network)";

/// What the commands that need the network say when there is none.
/// `true` if there is one.
fn connected(status: &Status, output: &mut Output<'_>) -> bool {
    if status.state == State::Connected {
        return true;
    }
    let sentence = status.state.sentence();
    output.failure(sentence.strip_suffix('.').unwrap_or(sentence));
    false
}

/// A wait has ended because the user asked to stop. The request is taken
/// from where it waits, so that the command ends like one that saw Ctrl+C
/// itself.
fn interrupted(output: &mut Output<'_>) {
    let _ = output.stopped();
}

fn row(output: &mut Output<'_>, label: &str, value: impl fmt::Display) {
    output.text(&format!("{label:<LABEL$}{value}\n"));
}

/// The lines of `ipconfig`; `all` adds what `ipconfig /all` shows.
fn show(status: &Status, all: bool, output: &mut Output<'_>) {
    if status.state == State::NoAdapter {
        output.text("This computer has no network adapter that DuffOS knows.\n");
        return;
    }
    row(output, "Computer name", &status.computer_name);
    row(output, "Adapter", status.adapter_words());
    if all {
        row(output, "MAC address", status.mac);
        row(output, "Link", status.link);
    }
    let state = match status.state {
        State::NoAddress if status.released => "no address: it was given back (\"ipconfig /renew\" asks for one)",
        State::NoAddress if status.automatic => "no address yet: a DHCP server is being asked",
        state => state.words(),
    };
    row(output, "State", state);
    if let Some(address) = status.address {
        row(output, "Address", address);
        row(output, "Mask", status.mask());
        row(output, "Gateway", status.gateway.map_or(String::from("none"), |gateway| gateway.to_string()));
        let dns: Vec<String> = status.dns.iter().map(ToString::to_string).collect();
        row(output, "DNS", if dns.is_empty() { String::from("none") } else { dns.join(", ") });
    }
    if !all {
        return;
    }
    match (status.source, status.dhcp_server) {
        (Source::Dhcp, Some(server)) => row(output, "Address from", format_args!("DHCP server {server}")),
        (Source::Dhcp, None) => row(output, "Address from", "a DHCP server"),
        (Source::Manual, _) => row(output, "Address from", "the settings (set by hand)"),
        (Source::Nobody, _) if status.automatic => row(output, "Address from", "a DHCP server, when one answers"),
        (Source::Nobody, _) => row(output, "Address from", "the settings (set by hand)"),
    }
    if status.source == Source::Dhcp && status.lease > 0 {
        row(
            output,
            "Lease",
            format_args!("{}, {} left", words::span(status.lease), words::span(status.lease_left)),
        );
    }
    match status.clock {
        Clock::Off => row(output, "Time", "from the clock of the computer (the time from the network is off)"),
        Clock::Waiting => row(output, "Time", "from the clock of the computer (no time server has answered yet)"),
        Clock::Set {
            server,
            seconds_ago,
            zone_minutes,
        } => row(
            output,
            "Time",
            format_args!(
                "from {server}, set {} ago, zone {}",
                words::span(seconds_ago),
                duffos_net::time::Zone(zone_minutes)
            ),
        ),
    }
    let counters = status.counters;
    row(
        output,
        "Sent",
        format_args!(
            "{}, {}",
            words::count(counters.sent_frames, "frame", "frames"),
            words::amount(counters.sent_bytes)
        ),
    );
    row(
        output,
        "Received",
        format_args!(
            "{}, {}",
            words::count(counters.received_frames, "frame", "frames"),
            words::amount(counters.received_bytes)
        ),
    );
    row(output, "Dropped", words::count(counters.dropped, "frame", "frames"));
}

pub(crate) fn ipconfig(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let word = match arguments {
        [] => "",
        [word] => word.trim_start_matches(['/', '-']),
        _ => {
            output.usage_error("too many arguments");
            return Outcome::Continue;
        }
    };
    if word.is_empty() && !arguments.is_empty() {
        output.usage_error(format_args!("unexpected argument \"{}\"", arguments[0]));
        return Outcome::Continue;
    }
    let renew = word.eq_ignore_ascii_case("renew");
    let release = word.eq_ignore_ascii_case("release");
    if word.is_empty() || word.eq_ignore_ascii_case("all") {
        let status = output.env().net_status();
        show(&status, !word.is_empty(), output);
    } else if renew || release {
        let status = output.env().net_status();
        match status.state {
            State::NoAdapter | State::NoCable => {
                connected(&status, output);
                return Outcome::Continue;
            }
            State::NoAddress | State::Connected => {}
        }
        if !status.automatic {
            output.failure(BY_HAND);
            return Outcome::Continue;
        }
        if renew {
            output.text("Asking a DHCP server for an address...\n");
        }
        let done = if renew { output.env().net_renew() } else { output.env().net_release() };
        match done {
            Ok(()) if renew => {
                let status = output.env().net_status();
                show(&status, false, output);
            }
            Ok(()) => output.text("The address was given back. \"ipconfig /renew\" asks for one again.\n"),
            Err(NetError::NotAllowed) => output.failure(BY_HAND),
            Err(NetError::TimedOut) => output.failure("no DHCP server answered; the network goes on asking"),
            Err(NetError::Interrupted) => interrupted(output),
            Err(error) => output.failure(error),
        }
    } else {
        output.usage_error(format_args!("unexpected argument \"{}\"", arguments[0]));
    }
    Outcome::Continue
}

/// The address a word of the command line stands for: itself, or what the
/// name servers say. Says why not, and returns `None`, if there is none.
fn address_of(name: &str, output: &mut Output<'_>) -> Option<Ipv4> {
    if let Some(address) = Ipv4::parse(name) {
        return Some(address);
    }
    match output.env().net_resolve(name, NAME_MS) {
        Ok(addresses) => match addresses.first() {
            Some(&address) => Some(address),
            None => {
                output.error(name, NetError::NameNotKnown);
                None
            }
        },
        Err(NetError::Interrupted) => {
            interrupted(output);
            None
        }
        Err(NetError::TimedOut) => {
            output.error(name, "no name server answered");
            None
        }
        Err(error) => {
            output.error(name, error);
            None
        }
    }
}

/// Waits, in steps, and gives up when Ctrl+C is pressed. `false` then.
fn pause(milliseconds: u64, output: &mut Output<'_>) -> bool {
    let mut left = milliseconds;
    while left > 0 {
        if output.stopped() {
            return false;
        }
        let step = left.min(STEP_MS);
        output.env().wait_ms(step);
        left -= step;
    }
    !output.stopped()
}

pub(crate) fn ping(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let mut target = None;
    let mut count = Some(PING_COUNT);
    let mut rest = arguments.iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "-t" | "/t" => count = None,
            "-n" | "/n" => match rest.next().and_then(|number| number.parse::<u32>().ok()) {
                Some(number) if (1..=10_000).contains(&number) => count = Some(number),
                _ => {
                    output.usage_error("-n takes a number from 1 to 10000");
                    return Outcome::Continue;
                }
            },
            word if target.is_none() && !word.starts_with('-') => target = Some(word),
            word => {
                output.usage_error(format_args!("unexpected argument \"{word}\""));
                return Outcome::Continue;
            }
        }
    }
    let Some(target) = target else {
        output.usage_error("missing name or address");
        return Outcome::Continue;
    };
    let status = output.env().net_status();
    if !connected(&status, output) {
        return Outcome::Continue;
    }
    let Some(address) = address_of(target, output) else {
        return Outcome::Continue;
    };
    if Ipv4::parse(target).is_some() {
        output.text(&format!("Pinging {address} with {} bytes:\n", duffos_net::PING_BYTES));
    } else {
        output.text(&format!("Pinging {target} [{address}] with {} bytes:\n", duffos_net::PING_BYTES));
    }

    let (mut sent, mut answered) = (0u32, 0u32);
    let (mut fastest, mut slowest, mut sum) = (u32::MAX, 0u32, 0u64);
    while count.is_none_or(|count| sent < count) {
        if sent > 0 && !pause(PING_GAP_MS, output) {
            break;
        }
        if output.stopped() {
            break;
        }
        match output.env().net_ping(address, sent as u16, PING_MS) {
            Ok(pong) => {
                sent += 1;
                answered += 1;
                fastest = fastest.min(pong.micros);
                slowest = slowest.max(pong.micros);
                sum += pong.micros as u64;
                output.text(&format!(
                    "Reply from {}: bytes={} time={} TTL={}\n",
                    pong.from,
                    pong.bytes,
                    pong.time(),
                    pong.ttl
                ));
            }
            Err(NetError::TimedOut) => {
                sent += 1;
                output.text(&format!("No answer in {}\n", words::span((PING_MS / 1000) as u32)));
            }
            Err(NetError::Interrupted) => {
                interrupted(output);
                break;
            }
            Err(error) => {
                output.failure(error);
                break;
            }
        }
    }
    if sent > 0 {
        let lost = sent - answered;
        output.text(&format!(
            "\nSent {sent}, answered {answered}, lost {lost} ({}%).\n",
            lost as u64 * 100 / sent as u64
        ));
    }
    if answered > 0 {
        let time = |micros: u32| match micros / 1000 {
            0 => String::from("<1 ms"),
            millis => format!("{millis} ms"),
        };
        output.text(&format!(
            "Fastest {}, slowest {}, average {}.\n",
            time(fastest),
            time(slowest),
            time((sum / answered as u64) as u32)
        ));
    }
    Outcome::Continue
}

pub(crate) fn nslookup(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let name = match arguments {
        [name] => name.as_str(),
        [] => {
            output.usage_error("missing name");
            return Outcome::Continue;
        }
        _ => {
            output.usage_error("too many arguments");
            return Outcome::Continue;
        }
    };
    if Ipv4::parse(name).is_some() {
        output.error(name, "is an address already; DuffOS looks up names, not addresses");
        return Outcome::Continue;
    }
    let status = output.env().net_status();
    if !connected(&status, output) {
        return Outcome::Continue;
    }
    match output.env().net_resolve(name, NAME_MS) {
        Ok(addresses) => {
            let servers: Vec<String> = status.dns.iter().map(ToString::to_string).collect();
            output.text(&format!("{:<10}{}\n", "Server", servers.join(", ")));
            output.text(&format!("{:<10}{name}\n", "Name"));
            for address in addresses {
                output.text(&format!("{:<10}{address}\n", "Address"));
            }
        }
        Err(NetError::Interrupted) => interrupted(output),
        Err(NetError::TimedOut) => output.error(name, "no name server answered"),
        Err(error) => output.error(name, error),
    }
    Outcome::Continue
}

pub(crate) fn arp(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    match arguments {
        [] => {}
        [word] if word == "-a" || word == "/a" => {}
        [word, ..] => {
            output.usage_error(format_args!("unexpected argument \"{word}\""));
            return Outcome::Continue;
        }
    }
    let status = output.env().net_status();
    if status.state == State::NoAdapter {
        connected(&status, output);
        return Outcome::Continue;
    }
    let neighbours = output.env().net_neighbours();
    if neighbours.is_empty() {
        output.text("No machine on the cable has been heard from yet.\n");
        return Outcome::Continue;
    }
    output.text(&format!("{:<17}{:<19}{}\n", "Address", "MAC address", "Heard"));
    for neighbour in neighbours {
        output.text(&format!(
            "{:<17}{:<19}{} ago\n",
            neighbour.address.to_string(),
            neighbour.mac.to_string(),
            words::span(neighbour.age_seconds)
        ));
    }
    Outcome::Continue
}

pub(crate) fn netstat(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    if !no_arguments(arguments, output) {
        return Outcome::Continue;
    }
    let status = output.env().net_status();
    if status.state == State::NoAdapter {
        connected(&status, output);
        return Outcome::Continue;
    }
    let sockets = match output.env().net_sockets() {
        Ok(sockets) => sockets,
        Err(error) => {
            output.failure(error);
            return Outcome::Continue;
        }
    };
    if sockets.is_empty() {
        output.text("No program has a socket open.\n");
        return Outcome::Continue;
    }
    output.text(&format!(
        "{:<6}{:<23}{:<23}{:<12}{}\n",
        "Kind", "Local", "Remote", "State", "Program"
    ));
    for socket in sockets {
        let remote = socket.remote.map_or(String::from("-"), |(address, port)| End(address, port).to_string());
        output.text(&format!(
            "{:<6}{:<23}{:<23}{:<12}{} ({})\n",
            socket.kind.words(),
            End(socket.local.0, socket.local.1).to_string(),
            remote,
            socket.state.words(),
            socket.name,
            socket.program
        ));
    }
    Outcome::Continue
}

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
    let request = http::request(url, &agent());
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

pub(crate) fn curl(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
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
