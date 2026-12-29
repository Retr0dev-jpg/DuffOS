//! `arp`: the machines heard on the cable.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_lang::{t, tf, tr};
use duffos_net::{State, words};

use super::Command;
use crate::net::connected;
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const ARP: Command = Command {
    name: "arp",
    arguments: "[-a]",
    summary: t!("list the machines heard on the cable"),
    more: &[],
    run: arp,
};

/// The width of the column with the addresses, if they are all of four bytes.
const ADDRESS: usize = 17;

fn arp(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    match arguments {
        [] => {}
        [word] if word == "-a" || word == "/a" => {}
        [word, ..] => {
            output.unexpected(word);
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
        output.line(tr("No machine on the cable has been heard from yet."));
        return Outcome::Continue;
    }
    // An address of sixteen bytes needs more room, and only a list that has one gives it.
    let longest = neighbours.iter().map(|neighbour| neighbour.address.to_string().len()).max().unwrap_or(0);
    let width = (longest + 2).max(ADDRESS);
    output.line(&format!("{:<width$}{:<19}{}", tr("Address"), tr("MAC address"), tr("Heard")));
    for neighbour in neighbours {
        output.line(&format!(
            "{:<width$}{:<19}{}",
            neighbour.address.to_string(),
            neighbour.mac.to_string(),
            tf!("{time} ago", time = words::span_shown(neighbour.age_seconds))
        ));
    }
    Outcome::Continue
}
