//! `nslookup`: asks the name servers for the addresses of a name.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_lang::{Word, t, tr};
use duffos_net::IpAddress;

use super::Command;
use crate::net::{NAME_MS, NetError, connected, interrupted};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const NSLOOKUP: Command = Command {
    name: "nslookup",
    arguments: t!("<name>"),
    summary: t!("ask the name servers for the addresses of a name"),
    more: &[],
    run: nslookup,
};

/// The width of the column with what a line is about.
const LABEL: usize = 10;

fn nslookup(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let name = match arguments {
        [name] => name.as_str(),
        [] => {
            output.usage_error(&Word(t!("missing name")));
            return Outcome::Continue;
        }
        _ => {
            output.usage_error(&Word(t!("too many arguments")));
            return Outcome::Continue;
        }
    };
    if IpAddress::parse(name).is_some() {
        output.error(name, &Word(t!("is an address already; DuffOS looks up names, not addresses")));
        return Outcome::Continue;
    }
    let status = output.env().net_status();
    if !connected(&status, output) {
        return Outcome::Continue;
    }
    match output.env().net_resolve(name, NAME_MS) {
        Ok(addresses) => {
            let of_six = output.env().net_status6().dns;
            let servers = status.dns.iter().map(ToString::to_string).chain(of_six.iter().map(ToString::to_string));
            let servers: Vec<String> = servers.collect();
            output.line(&format!("{:<LABEL$}{}", tr("Server"), servers.join(", ")));
            output.line(&format!("{:<LABEL$}{name}", tr("Name")));
            for address in addresses {
                output.line(&format!("{:<LABEL$}{address}", tr("Address")));
            }
        }
        Err(NetError::Interrupted) => interrupted(output),
        Err(NetError::TimedOut) => output.error(name, &Word(t!("no name server answered"))),
        Err(error) => output.error(name, &error),
    }
    Outcome::Continue
}
