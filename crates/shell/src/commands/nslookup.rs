//! `nslookup`: asks the name servers for the addresses of a name.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_net::Ipv4;

use super::Command;
use crate::net::{NAME_MS, NetError, connected, interrupted};
use crate::output::Output;
use crate::{Outcome, Shell};

pub(super) const NSLOOKUP: Command = Command {
    name: "nslookup",
    arguments: "<name>",
    summary: "ask the name servers for the addresses of a name",
    run: nslookup,
};

fn nslookup(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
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
