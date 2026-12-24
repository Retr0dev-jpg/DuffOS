//! `netstat`: the sockets of the programs.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_lang::{t, tr};
use duffos_net::State;
use duffos_net::peers::End;

use super::{Command, no_arguments};
use crate::net::connected;
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const NETSTAT: Command = Command {
    name: "netstat",
    arguments: "",
    summary: t!("list the sockets of the programs"),
    more: &[],
    run: netstat,
};

fn netstat(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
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
            output.failure(&error);
            return Outcome::Continue;
        }
    };
    if sockets.is_empty() {
        output.line(tr("No program has a socket open."));
        return Outcome::Continue;
    }
    // What the rows say of a socket is the same in every language, as its
    // address is: a script can look for "listening".
    output.line(&format!(
        "{:<6}{:<23}{:<23}{:<12}{}",
        tr("Kind"),
        tr("Local"),
        tr("Remote"),
        tr("State"),
        tr("Program")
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
