//! `firewall`: what the firewall does, who has gone where, and what was kept from the programs.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_lang::{Plain, Say, Speaker, Word, said, say, shown, t, tr};
use duffos_net::firewall::{Network, Open};
use duffos_net::network::network_name;
use duffos_net::peers::SocketState;
use duffos_net::traffic::{Connection, Here, KeptOut, Place, Traffic};
use duffos_net::words::Amount;

use super::{Command, LINES_PER_CHECK, More};
use crate::net::NetError;
use crate::output::Output;
use crate::{Outcome, Shell};

/// The width of the first column of `firewall`.
const LABEL: usize = 18;

pub(super) const FIREWALL: Command = Command {
    name: "firewall",
    arguments: t!("[<list>]"),
    summary: t!("show who goes where on the network, and who may not"),
    more: &[
        More::Option("programs", t!("what each program has sent and received since the start")),
        More::Option("connections", t!("the connections there are, each with its number")),
        More::Option("kept", t!("what the programs were kept from, the last of it first")),
        More::Option("forget", t!("forget what they were kept from")),
        More::Option("network", t!("which network this is, and whether it is one at home")),
        More::Option("end <number>", t!("end a connection")),
        More::Option("mode ask", t!("ask before a program reaches a new server")),
        More::Option("mode allowed", t!("only what was allowed gets out, and nobody is asked")),
        More::Option("mode blocked", t!("nothing gets out or in, as if the cable was not there")),
        More::Option("network home", t!("other devices of this network can reach what is open to them")),
        More::Option("network public", t!("nobody can connect to this computer in this network")),
    ],
    run: firewall,
};

/// Where the registry has the mode, and what each of them does. The first one holds if nothing is there, or something
/// that is none of them.
const MODE: &str = "system/firewall/mode";
const MODES: [(&str, &str); 3] = [
    ("ask", t!("asks before a program reaches a new server")),
    ("allowed", t!("only what was allowed gets out")),
    ("blocked", t!("blocks everything")),
];

fn firewall(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let words: Vec<String> = arguments.iter().map(|word| word.to_ascii_lowercase()).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let done = match words[..] {
        [] => state(output),
        ["programs"] => output.env().firewall_programs().map(|programs| list_programs(&programs, output)),
        ["connections"] => connections(output),
        ["kept"] => output.env().firewall_kept_out().map(|kept_out| list_kept_out(&kept_out, output)),
        ["forget"] => output.env().firewall_forget(),
        ["end", number] => {
            end(number, output);
            Ok(())
        }
        ["mode", mode] if MODES.iter().any(|(name, _)| *name == mode) => {
            change(mode, output);
            Ok(())
        }
        ["mode"] => {
            let (_, does) = mode(output);
            output.line(tr(does));
            Ok(())
        }
        ["mode", _] => {
            output.failure(&Word(t!("the mode is one of these: ask, allowed, blocked")));
            Ok(())
        }
        ["end"] => {
            output.failure(&Word(t!("the number of a connection is missing (\"firewall connections\" shows them)")));
            Ok(())
        }
        ["network"] => output.env().firewall_networks().map(|networks| list_networks(&networks, output)),
        ["network", word] => match [Network::Home, Network::Public].into_iter().find(|kind| network_name(*kind) == word) {
            Some(kind) => say_network(kind, output),
            None => {
                output.failure(&Word(t!("a network is one of these: home, public")));
                Ok(())
            }
        },
        ["mode" | "end" | "network", _, ..] => {
            output.unexpected(&arguments[2]);
            Ok(())
        }
        ["programs" | "connections" | "kept" | "forget", ..] => {
            output.unexpected(&arguments[1]);
            Ok(())
        }
        _ => {
            output.unexpected(&arguments[0]);
            Ok(())
        }
    };
    if let Err(error) = done {
        output.failure(&error);
    }
    Outcome::Continue
}

/// The mode there is now: its name, and what it does.
fn mode(output: &mut Output<'_>) -> (&'static str, &'static str) {
    let kept = output.env().registry_list(MODE).unwrap_or_default();
    let is_it = |(name, _): &&(&str, &str)| kept.iter().any(|(key, value)| key == MODE && value == name);
    *MODES.iter().find(is_it).unwrap_or(&MODES[0])
}

fn row(output: &mut Output<'_>, label: &'static str, value: &dyn Say) {
    output.line(&format!("{:<LABEL$}{}", tr(label), shown(value)));
}

fn state(output: &mut Output<'_>) -> Result<(), NetError> {
    let programs = output.env().firewall_programs()?.len();
    let connections = output.env().firewall_connections()?.len();
    let kept_out = output.env().firewall_kept_out()?.len();
    let networks = output.env().firewall_networks()?;
    let (name, does) = mode(output);
    row(output, t!("Mode"), &Plain(format!("{name}: {}", tr(does))));
    match networks.first() {
        Some(here) => row(output, t!("This network"), &Plain(format!("{}: {}", addresses(here), tr(kind_of(here))))),
        None => row(output, t!("This network"), &Word(t!("not connected"))),
    }
    row(output, t!("Programs"), &Plain(programs));
    row(output, t!("Connections"), &Plain(connections));
    row(output, t!("Kept out"), &Plain(kept_out));
    Ok(())
}

fn change(mode: &str, output: &mut Output<'_>) {
    let env = output.env();
    if let Err(reason) = env.as_administrator().and_then(|()| env.registry_set(MODE, mode)) {
        output.failure(&Plain(reason));
    }
}

/// The addresses of a network, as in `10.0.2.0/24`.
fn addresses(here: &Here) -> String {
    here.place.map_or_else(|| format!("{}/{}", here.address, here.prefix), |place| place.shown())
}

/// What is known of a network.
fn kind_of(here: &Here) -> &'static str {
    match here {
        Here { is_home: true, .. } => t!("at home"),
        Here { is_said: true, .. } => t!("public"),
        Here { place: None, .. } => t!("public (nobody knows which one it is)"),
        _ => t!("public (nobody has said what it is)"),
    }
}

fn list_networks(networks: &[Here], output: &mut Output<'_>) {
    let head = format!("{:<20}{:<20}{}", tr("Addresses"), tr("Router"), tr("State"));
    let lines = networks.iter().map(|here| {
        let router = here.place.map_or(String::from("-"), |place| place.router().to_string());
        format!("{:<20}{router:<20}{}", addresses(here), tr(kind_of(here)))
    });
    list(&head, t!("The computer is in no network."), lines, output);
}

/// Says what kind of network the computer is in.
fn say_network(kind: Network, output: &mut Output<'_>) -> Result<(), NetError> {
    let networks = output.env().firewall_networks()?;
    if networks.is_empty() {
        output.failure(&Word(t!("the computer is in no network")));
        return Ok(());
    }
    let Some(place) = networks.iter().find_map(|here| here.place) else {
        output.failure(&Word(t!("the router has not said which network this is, so it stays public")));
        return Ok(());
    };
    let env = output.env();
    if let Err(reason) = env.as_administrator().and_then(|()| env.registry_set(&place.key(), network_name(kind))) {
        output.failure(&Plain(reason));
    }
    Ok(())
}

fn end(number: &str, output: &mut Output<'_>) {
    let ended = match number.parse() {
        Ok(number) => output.env().firewall_end(number),
        Err(_) => Ok(false),
    };
    match ended {
        Ok(true) => {}
        Ok(false) => output.error(number, &Word(t!("there is no connection with this number"))),
        Err(error) => output.error(number, &error),
    }
}

/// The other end of something: "files.lab:80 (10.77.0.1)", or the address alone if there is no name.
struct Other<'a> {
    to: &'a Place,
    has_come_in: bool,
}

impl Say for Other<'_> {
    fn say(&self, to: &mut Speaker<'_>) -> core::fmt::Result {
        let shown = self.to.shown().unwrap_or_else(|| String::from("-"));
        let address = self.to.address.filter(|_| self.to.host.is_some()).map(|address| format!(" ({address})")).unwrap_or_default();
        if self.has_come_in {
            return say!(to, "from {address}", address = Plain(format_args!("{shown}{address}")));
        }
        Plain(format_args!("{shown}{address}")).say(to)
    }
}

/// Writes the lines of a list, or `none` if there are none, and stops when the user wants that.
fn list(head: &str, none: &'static str, lines: impl ExactSizeIterator<Item = String>, output: &mut Output<'_>) {
    if lines.len() == 0 {
        output.line(tr(none));
        return;
    }
    output.line(head);
    for (index, line) in lines.enumerate() {
        if index % LINES_PER_CHECK == 0 && output.stopped() {
            break;
        }
        output.line(&line);
    }
}

fn list_programs(programs: &[Traffic], output: &mut Output<'_>) {
    let head = format!("{:<12}{:<12}{:<8}{}", tr("Sent"), tr("Received"), tr("Open|connections"), tr("Program"));
    let lines = programs.iter().map(|program| {
        let state = match (program.runs, program.has_rules_for_now) {
            (true, true) => tr("runs; something was allowed or refused until it ends"),
            (true, false) => tr("runs"),
            (false, _) => tr("has ended"),
        };
        format!(
            "{:<12}{:<12}{:<8}{} ({state})",
            shown(&Amount(program.sent)).to_string(),
            shown(&Amount(program.received)).to_string(),
            program.connections,
            program.name
        )
    });
    list(&head, t!("No program has used the network yet."), lines, output);
}

fn connections(output: &mut Output<'_>) -> Result<(), NetError> {
    let is_public = output.env().firewall_networks()?.first().is_some_and(|here| !here.is_home);
    let connections = output.env().firewall_connections()?;
    list_connections(&connections, is_public, output);
    Ok(())
}

/// Who may come to a port that is open to these.
fn who_may_come(open: Open, is_public: bool) -> &'static str {
    match (open.local, open.internet) {
        (false, false) => tr("closed"),
        _ if is_public => tr("closed in a public network"),
        (true, false) => tr("open to the own network"),
        (true, true) => tr("open to all"),
        (false, true) => tr("open to the Internet alone"),
    }
}

fn list_connections(connections: &[Connection], is_public: bool, output: &mut Output<'_>) {
    let head = format!("{:<8}{:<6}{:<12}{:<22}{}", tr("Number"), tr("Kind"), tr("State"), tr("Program"), tr("Other end"));
    let lines = connections.iter().map(|connection| {
        let other = match connection.state {
            SocketState::Listening | SocketState::Bound if connection.to.address.is_none() => {
                let waits = format!("{}", shown(&said!("waits on port {port}", port = Plain(connection.local_port))));
                match connection.open {
                    Some(open) => format!("{waits} ({})", who_may_come(open, is_public)),
                    None => waits,
                }
            }
            _ => shown(&Other { to: &connection.to, has_come_in: connection.has_come_in }).to_string(),
        };
        format!(
            "{:<8}{:<6}{:<12}{:<22}{other}",
            connection.number,
            connection.kind.words(),
            connection.state.words(),
            format!("{} ({})", connection.name, connection.program)
        )
    });
    list(&head, t!("No program has a connection."), lines, output);
}

fn list_kept_out(kept_out: &[KeptOut], output: &mut Output<'_>) {
    let head = format!("{:<18}{:<8}{:<6}{:<22}{}", tr("Last"), tr("Times"), tr("Kind"), tr("Program"), tr("Other end"));
    let lines = kept_out.iter().map(|kept| {
        let other = match (kept.has_come_in, kept.to.address) {
            (true, Some(address)) => {
                shown(&said!("from {address} to port {port}", address = Plain(address), port = Plain(kept.to.port))).to_string()
            }
            _ => shown(&Other { to: &kept.to, has_come_in: false }).to_string(),
        };
        let last = kept.last.map(|at| format!("{}-{:02}-{:02} {:02}:{:02}", at.year, at.month, at.day, at.hour, at.minute));
        format!(
            "{:<18}{:<8}{:<6}{:<22}{other}",
            last.as_deref().unwrap_or("-"),
            kept.times,
            kept.kind.map_or("-", |kind| kind.words()),
            kept.name,
        )
    });
    list(&head, t!("Nothing was kept from any program."), lines, output);
}
