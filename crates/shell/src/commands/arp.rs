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
    output.line(&format!("{:<17}{:<19}{}", tr("Address"), tr("MAC address"), tr("Heard")));
    for neighbour in neighbours {
        output.line(&format!(
            "{:<17}{:<19}{}",
            neighbour.address.to_string(),
            neighbour.mac.to_string(),
            tf!("{time} ago", time = words::span_shown(neighbour.age_seconds))
        ));
    }
    Outcome::Continue
}
