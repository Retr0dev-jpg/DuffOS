//! `arp`: the machines heard on the cable.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_net::{State, words};

use super::Command;
use crate::net::connected;
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const ARP: Command = Command {
    name: "arp",
    arguments: "[-a]",
    summary: "list the machines heard on the cable",
    run: arp,
};

fn arp(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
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
