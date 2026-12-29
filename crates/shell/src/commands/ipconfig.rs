//! `ipconfig`: how the network stands, and the address renewed or given
//! back.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use duffos_lang::{Plain, Said, Say, Word, said, shown, t, tr};
use duffos_net::status::{Clock, State6, Status6};
use duffos_net::{Source, State, Status, words};

use super::Command;
use crate::net::{NetError, connected, interrupted};
use crate::output::Output;
use crate::{Outcome, Shell};

/// The width of the first column of `ipconfig`.
const LABEL: usize = 18;

/// What `ipconfig /renew` and `/release` say where nobody gave the address.
const BY_HAND: Word = Word(t!("the address is set by hand; there is no DHCP server to ask (Settings, page Network)"));

pub(super) const IPCONFIG: Command = Command {
    name: "ipconfig",
    arguments: "[/all | /renew | /release]",
    summary: t!("show the network; renew the address or give it back"),
    more: &[],
    run: ipconfig,
};

const NONE: Word = Word(t!("none"));

/// Shows one line: `label`, a text that is marked for translation, and what
/// there is to say about it.
fn row(output: &mut Output<'_>, label: &'static str, value: &dyn Say) {
    output.line(&format!("{:<LABEL$}{}", tr(label), shown(value)));
}

/// What went over the cable: how many frames, and how much is in them.
fn frames(count: u64) -> Said {
    if count == 1 { said!("1 frame") } else { said!("{count} frames", count = Plain(count)) }
}

fn traffic(count: u64, bytes: u64) -> Plain<String> {
    Plain(format!("{}, {}", shown(&frames(count)), shown(&words::Amount(bytes))))
}

/// The lines about IPv6. Where no router offers it there is nothing to say.
fn show_six(six: &Status6, all: bool, output: &mut Output<'_>) {
    if six.given().next().is_none() {
        return;
    }
    for own in six.given() {
        row(output, t!("IPv6 address"), &Plain(own.address));
        if !all {
            continue;
        }
        const LEFT: &str = t!("IPv6 valid for");
        match (own.valid_left.map(words::Span), own.state) {
            (Some(time), State6::Old) => row(output, LEFT, &said!("{time}, and for nothing new", time = time)),
            (Some(time), _) => row(output, LEFT, &time),
            (None, _) => row(output, LEFT, &Word(t!("no end"))),
        }
    }
    if let Some(own) = six.of_the_cable().filter(|_| all) {
        row(output, t!("IPv6 link-local"), &Plain(own.address));
    }
    match six.router {
        Some(router) => row(output, t!("IPv6 router"), &Plain(router)),
        None => row(output, t!("IPv6 router"), &NONE),
    }
    if !six.dns.is_empty() {
        let dns: Vec<String> = six.dns.iter().map(ToString::to_string).collect();
        row(output, t!("IPv6 DNS"), &Plain(dns.join(", ")));
    }
}

/// The lines of `ipconfig`; `all` adds what `ipconfig /all` shows.
fn show(status: &Status, six: &Status6, all: bool, output: &mut Output<'_>) {
    if status.state == State::NoAdapter {
        output.line(&format!("{}.", tr(status.sentence())));
        if let Some(why) = status.why_unused() {
            output.line(&format!("{}.", shown(&why)));
        }
        return;
    }
    row(output, t!("Computer name"), &Plain(&status.computer_name));
    row(output, t!("Adapter"), &Plain(status.adapter_words()));
    if all {
        row(output, t!("MAC address"), &Plain(status.mac));
        row(output, t!("Link"), &status.link);
    }
    let state = match status.state {
        _ if status.blocked => t!("blocked by the firewall"),
        State::NoAddress if status.released => {
            t!("no address: it was given back (\"ipconfig /renew\" asks for one)")
        }
        State::NoAddress if status.automatic => t!("no address yet: a DHCP server is being asked"),
        State::Connected if status.address.is_none() => t!("connected, over IPv6 only"),
        state => state.words(),
    };
    row(output, t!("State"), &Word(state));
    if let Some(address) = status.address {
        row(output, t!("Address"), &Plain(address));
        row(output, t!("Mask"), &Plain(status.mask()));
        match status.gateway {
            Some(gateway) => row(output, t!("Gateway"), &Plain(gateway)),
            None => row(output, t!("Gateway"), &NONE),
        }
        let dns: Vec<String> = status.dns.iter().map(ToString::to_string).collect();
        if dns.is_empty() {
            row(output, t!("DNS"), &NONE);
        } else {
            row(output, t!("DNS"), &Plain(dns.join(", ")));
        }
    }
    show_six(six, all, output);
    if !all {
        return;
    }
    let from = match (status.source, status.dhcp_server) {
        (Source::Dhcp, Some(server)) => said!("DHCP server {server}", server = Plain(server)),
        (Source::Dhcp, None) => said!("a DHCP server"),
        (Source::Manual, _) => said!("the settings (set by hand)"),
        (Source::Nobody, _) if status.automatic => said!("a DHCP server, when one answers"),
        (Source::Nobody, _) => said!("the settings (set by hand)"),
    };
    row(output, t!("Address from"), &from);
    if status.source == Source::Dhcp && status.lease > 0 {
        let (lease, left) = (words::Span(status.lease), words::Span(status.lease_left));
        row(output, t!("Lease"), &said!("{lease}, {left} left", lease = lease, left = left));
    }
    let time = match status.clock {
        Clock::Off => said!("from the clock of the computer (the time from the network is off)"),
        Clock::Waiting => said!("from the clock of the computer (no time server has answered yet)"),
        Clock::Set {
            server,
            seconds_ago,
            zone_minutes,
        } => said!(
            "from {server}, set {time} ago, zone {zone}",
            server = Plain(server),
            time = words::Span(seconds_ago),
            zone = Plain(duffos_net::time::Zone(zone_minutes))
        ),
    };
    row(output, t!("Time"), &time);
    let counters = status.counters;
    row(output, t!("Sent"), &traffic(counters.sent_frames, counters.sent_bytes));
    row(output, t!("Received"), &traffic(counters.received_frames, counters.received_bytes));
    row(output, t!("Dropped"), &frames(counters.dropped));
}

fn ipconfig(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let word = match arguments {
        [] => "",
        [word] => word.trim_start_matches(['/', '-']),
        _ => {
            output.usage_error(&Word(t!("too many arguments")));
            return Outcome::Continue;
        }
    };
    if word.is_empty() && !arguments.is_empty() {
        output.unexpected(&arguments[0]);
        return Outcome::Continue;
    }
    let renew = word.eq_ignore_ascii_case("renew");
    let release = word.eq_ignore_ascii_case("release");
    if word.is_empty() || word.eq_ignore_ascii_case("all") {
        let (status, six) = (output.env().net_status(), output.env().net_status6());
        show(&status, &six, !word.is_empty(), output);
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
            output.failure(&BY_HAND);
            return Outcome::Continue;
        }
        if renew {
            output.line(tr("Asking a DHCP server for an address..."));
        }
        let done = if renew { output.env().net_renew() } else { output.env().net_release() };
        match done {
            Ok(()) if renew => {
                let (status, six) = (output.env().net_status(), output.env().net_status6());
                show(&status, &six, false, output);
            }
            Ok(()) => output.line(tr("The address was given back. \"ipconfig /renew\" asks for one again.")),
            Err(NetError::NotAllowed) => output.failure(&BY_HAND),
            Err(NetError::TimedOut) => output.failure(&Word(t!("no DHCP server answered; the network goes on asking"))),
            Err(NetError::Interrupted) => interrupted(output),
            Err(error) => output.failure(&error),
        }
    } else {
        output.unexpected(&arguments[0]);
    }
    Outcome::Continue
}
