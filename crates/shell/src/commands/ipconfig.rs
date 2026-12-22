//! `ipconfig`: how the network stands, and the address renewed or given
//! back.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use duffos_net::status::{Clock, NO_WIFI};
use duffos_net::{Source, State, Status, words};

use super::Command;
use crate::net::{NetError, connected, interrupted};
use crate::output::Output;
use crate::{Outcome, Shell};

/// The width of the first column of `ipconfig`.
const LABEL: usize = 18;

/// What `ipconfig /renew` and `/release` say where nobody gave the address.
const BY_HAND: &str = "the address is set by hand; there is no DHCP server to ask (Settings, page Network)";

pub(super) const IPCONFIG: Command = Command {
    name: "ipconfig",
    arguments: "[/all | /renew | /release]",
    summary: "show the network; renew the address or give it back",
    run: ipconfig,
};

fn row(output: &mut Output<'_>, label: &str, value: impl fmt::Display) {
    output.text(&format!("{label:<LABEL$}{value}\n"));
}

/// The lines of `ipconfig`; `all` adds what `ipconfig /all` shows.
fn show(status: &Status, all: bool, output: &mut Output<'_>) {
    if status.state == State::NoAdapter {
        output.text("This computer has no network adapter that DuffOS knows.\n");
        if status.wifi_unused {
            output.text(&format!("{NO_WIFI}.\n"));
        }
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

fn ipconfig(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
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
